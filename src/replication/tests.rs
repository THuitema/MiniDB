use super::{Follower, Leader};
use crate::network::{ClientRequest, Connection, Message, Payload, Replicate};
use crate::storage::Storage;
use std::io::{self, ErrorKind};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

pub(super) fn connected_pair() -> io::Result<(Connection<TcpStream>, TcpStream)> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let peer = TcpStream::connect(listener.local_addr()?)?;
    let (node, _) = listener.accept()?;
    for stream in [&peer, &node] {
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    }
    Ok((Connection::new(peer), node))
}

struct TestLog(PathBuf);

impl TestLog {
    fn create() -> (Self, Storage) {
        let path = std::env::temp_dir().join(format!("mini-db-{}.log", rand::random::<u128>()));
        let storage = Storage::create(&path).unwrap();
        (Self(path), storage)
    }
}

impl Drop for TestLog {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn request(message: Message) -> ClientRequest {
    match message.payload {
        Some(Payload::Request(request)) => request,
        _ => panic!("expected a client request"),
    }
}

fn replication(message: Message) -> Replicate {
    match message.payload {
        Some(Payload::Replicate(replicate)) => replicate,
        _ => panic!("expected a replication message"),
    }
}

mod leader {
    use super::*;
    use crate::replication::leader::{replication_lag, run_ack_listener};

    #[test]
    fn put_returns_success() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);
        let put = Message::request_put(b"k".to_vec(), b"v".to_vec());

        let outcome = leader.process_request(request(put));
        assert_eq!(outcome.response, Message::response_success());
        assert_eq!(
            outcome.replication,
            Some(Message::replicate_put(1, b"k".to_vec(), b"v".to_vec()))
        );
        let outcome = leader.process_request(request(Message::request_get(b"k".to_vec())));
        assert_eq!(outcome.response, Message::response_value(b"v".to_vec()));
        assert_eq!(outcome.replication, None);
    }

    #[test]
    fn get_existing_key_returns_value() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);

        let put = Message::request_put(b"k".to_vec(), b"v".to_vec());
        let outcome = leader.process_request(request(put));
        assert_eq!(outcome.response, Message::response_success());
        assert_eq!(
            outcome.replication,
            Some(Message::replicate_put(1, b"k".to_vec(), b"v".to_vec()))
        );

        let get = Message::request_get(b"k".to_vec());
        let outcome = leader.process_request(request(get));
        assert_eq!(outcome.response, Message::response_value(b"v".to_vec()));
        assert_eq!(outcome.replication, None);
    }

    #[test]
    fn get_missing_key_returns_not_found() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);
        let get = Message::request_get(b"missing".to_vec());

        let outcome = leader.process_request(request(get));
        assert_eq!(outcome.response, Message::response_not_found());
        assert_eq!(outcome.replication, None);
    }

    #[test]
    fn put_overwrites_existing_value() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);
        let put1 = Message::request_put(b"k".to_vec(), b"v".to_vec());
        leader.process_request(request(put1));

        let put2 = Message::request_put(b"k".to_vec(), b"v2".to_vec());
        leader.process_request(request(put2));

        let get = Message::request_get(b"k".to_vec());
        let outcome = leader.process_request(request(get));
        assert_eq!(outcome.response, Message::response_value(b"v2".to_vec()));
        assert_eq!(outcome.replication, None);
    }

    #[test]
    fn delete_existing_key_returns_value() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);
        let put = Message::request_put(b"k".to_vec(), b"v".to_vec());
        leader.process_request(request(put));

        let delete = Message::request_delete(b"k".to_vec());

        let outcome = leader.process_request(request(delete));
        assert_eq!(outcome.response, Message::response_value(b"v".to_vec()));
        assert_eq!(
            outcome.replication,
            Some(Message::replicate_delete(2, b"k".to_vec()))
        );
    }

    #[test]
    fn delete_missing_key_returns_not_found() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);

        let delete = Message::request_delete(b"k".to_vec());
        let outcome = leader.process_request(request(delete));
        assert_eq!(outcome.response, Message::response_not_found());
        assert_eq!(outcome.replication, None);

        let get = Message::request_get(b"k".to_vec());
        let outcome = leader.process_request(request(get));
        assert_eq!(outcome.response, Message::response_not_found());
        assert_eq!(outcome.replication, None);

        let put = Message::request_put(b"k".to_vec(), b"v".to_vec());
        let outcome = leader.process_request(request(put));
        assert_eq!(outcome.response, Message::response_success());
        assert_eq!(
            outcome.replication,
            Some(Message::replicate_put(1, b"k".to_vec(), b"v".to_vec()))
        );
    }

    #[test]
    fn invalid_request_returns_error() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);

        let request = ClientRequest { operation: None };
        let outcome = leader.process_request(request);
        assert_eq!(
            outcome.response,
            Message::response_error("Invalid request".to_string())
        );
        assert_eq!(outcome.replication, None);
    }

    #[test]
    fn rejects_replication_message() -> io::Result<()> {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);
        let (mut peer, stream) = connected_pair()?;
        peer.send(&Message::replicate_put(1, b"k".to_vec(), b"v".to_vec()))?;

        let error = leader.handle_connection(stream).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(peer.receive()?, None);
        let get = Message::request_get(b"k".to_vec());
        assert_eq!(
            leader.process_request(request(get)).response,
            Message::response_not_found()
        );
        Ok(())
    }

    #[test]
    fn consecutive_writes_increment_sequence_num() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);

        let put1 = Message::request_put(b"a".to_vec(), b"1".to_vec());
        let outcome = leader.process_request(request(put1));
        assert_eq!(outcome.response, Message::response_success());
        assert_eq!(
            outcome.replication,
            Some(Message::replicate_put(1, b"a".to_vec(), b"1".to_vec()))
        );

        let put2 = Message::request_put(b"b".to_vec(), b"2".to_vec());
        let outcome = leader.process_request(request(put2));
        assert_eq!(outcome.response, Message::response_success());
        assert_eq!(
            outcome.replication,
            Some(Message::replicate_put(2, b"b".to_vec(), b"2".to_vec()))
        );

        let put3 = Message::request_put(b"a".to_vec(), b"3".to_vec());
        let outcome = leader.process_request(request(put3));
        assert_eq!(outcome.response, Message::response_success());
        assert_eq!(
            outcome.replication,
            Some(Message::replicate_put(3, b"a".to_vec(), b"3".to_vec()))
        );

        let delete = Message::request_delete(b"b".to_vec());
        let outcome = leader.process_request(request(delete));
        assert_eq!(outcome.response, Message::response_value(b"2".to_vec()));
        assert_eq!(
            outcome.replication,
            Some(Message::replicate_delete(4, b"b".to_vec()))
        );
    }

    #[test]
    fn reads_do_not_increment_sequence_num() {
        let (_log, mut storage) = TestLog::create();
        storage.put(b"k".to_vec(), b"v".to_vec()).unwrap();
        let mut leader = Leader::new(storage);

        leader.process_request(request(Message::request_get(b"k".to_vec())));
        leader.process_request(request(Message::request_get(b"missing".to_vec())));

        let put = Message::request_put(b"k".to_vec(), b"v".to_vec());
        let outcome = leader.process_request(request(put));
        assert_eq!(outcome.response, Message::response_success());
        assert_eq!(
            outcome.replication,
            Some(Message::replicate_put(1, b"k".to_vec(), b"v".to_vec()))
        );
    }

    #[test]
    fn failed_write_does_not_increment_sequence_num() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);

        let put = Message::request_put(b"k".to_vec(), vec![0; 10000]); // value is too big
        let outcome = leader.process_request(request(put));
        assert_eq!(
            outcome.response,
            Message::response_error("value size exceeds limit".to_string())
        );
        assert_eq!(outcome.replication, None);

        let put = Message::request_put(b"k".to_vec(), b"v".to_vec());
        let outcome = leader.process_request(request(put));
        assert_eq!(outcome.response, Message::response_success());
        assert_eq!(
            outcome.replication,
            Some(Message::replicate_put(1, b"k".to_vec(), b"v".to_vec()))
        );
    }

    #[test]
    fn test_replication_lag() {
        assert_eq!(replication_lag(10, 10, 10), Some(0));
        assert_eq!(replication_lag(10, 10, 7), Some(3));
        assert_eq!(replication_lag(10, 7, 7), Some(3));
        assert_eq!(replication_lag(10, 10, 11), None);
    }

    #[test]
    fn ack_updates_last_acknowledged() -> io::Result<()> {
        let (mut follower, stream) = connected_pair()?;
        follower.send(&Message::ack(5))?;
        drop(follower);

        assert_eq!(run_ack_listener(Connection::new(stream))?, 5);
        Ok(())
    }

    #[test]
    fn duplicate_ack_does_not_change_progress() -> io::Result<()> {
        let (mut follower, stream) = connected_pair()?;
        follower.send(&Message::ack(5))?;
        follower.send(&Message::ack(5))?;
        drop(follower);

        assert_eq!(run_ack_listener(Connection::new(stream))?, 5);
        Ok(())
    }

    #[test]
    fn older_ack_does_not_change_progress() -> io::Result<()> {
        let (mut follower, stream) = connected_pair()?;
        follower.send(&Message::ack(5))?;
        follower.send(&Message::ack(4))?;
        drop(follower);

        assert_eq!(run_ack_listener(Connection::new(stream))?, 5);
        Ok(())
    }

    #[test]
    fn unsupported_message_in_ack_listener_returns_error() -> io::Result<()> {
        let (mut follower, stream) = connected_pair()?;
        follower.send(&Message::response_success())?;
        drop(follower);

        let error = run_ack_listener(Connection::new(stream)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        Ok(())
    }

    #[test]
    fn listener_exits_on_follower_disconnect() -> io::Result<()> {
        let (follower, stream) = connected_pair()?;
        drop(follower);

        assert_eq!(run_ack_listener(Connection::new(stream))?, 0);
        Ok(())
    }
}

mod follower {
    use super::*;
    use std::sync::RwLock;

    fn assert_write_rejected(write: Message) {
        let (_log, mut storage) = TestLog::create();
        storage.put("k", "original").unwrap();
        let storage = RwLock::new(storage);

        assert_eq!(
            Follower::process_request(&storage, request(write)),
            Message::response_error("Follower node is read-only".to_string())
        );
        assert_eq!(
            Follower::process_request(&storage, request(Message::request_get(b"k".to_vec()))),
            Message::response_value(b"original".to_vec())
        );
    }

    #[test]
    fn put_is_rejected() {
        assert_write_rejected(Message::request_put(b"k".to_vec(), b"new".to_vec()));
    }

    #[test]
    fn delete_is_rejected() {
        assert_write_rejected(Message::request_delete(b"k".to_vec()));
    }

    #[test]
    fn get_existing_key_returns_value() {
        let (_log, mut storage) = TestLog::create();
        storage.put("k", "v").unwrap();
        let storage = RwLock::new(storage);

        let get = Message::request_get(b"k".to_vec());
        assert_eq!(
            Follower::process_request(&storage, request(get)),
            Message::response_value(b"v".to_vec())
        );
    }

    #[test]
    fn get_missing_key_returns_not_found() {
        let (_log, storage) = TestLog::create();
        let storage = RwLock::new(storage);
        let get = Message::request_get(b"missing".to_vec());

        assert_eq!(
            Follower::process_request(&storage, request(get)),
            Message::response_not_found()
        );
    }

    #[test]
    fn replicated_put_stores_value() {
        let (_log, storage) = TestLog::create();
        let storage = RwLock::new(storage);
        let mut last_applied = 0;

        let put = Message::replicate_put(1, b"k".to_vec(), b"v".to_vec());
        Follower::process_replication(&storage, &mut last_applied, replication(put)).unwrap();

        let get = Message::request_get(b"k".to_vec());
        assert_eq!(
            Follower::process_request(&storage, request(get)),
            Message::response_value(b"v".to_vec())
        );
    }

    #[test]
    fn replicated_put_overwrites_value() {
        let (_log, mut storage) = TestLog::create();
        storage.put("k", "v1").unwrap();
        let storage = RwLock::new(storage);
        let mut last_applied = 0;

        let put = Message::replicate_put(1, b"k".to_vec(), b"v2".to_vec());
        Follower::process_replication(&storage, &mut last_applied, replication(put)).unwrap();

        let get = Message::request_get(b"k".to_vec());
        assert_eq!(
            Follower::process_request(&storage, request(get)),
            Message::response_value(b"v2".to_vec())
        );
    }

    #[test]
    fn replicated_delete_removes_value() {
        let (_log, mut storage) = TestLog::create();
        storage.put("k", "v").unwrap();
        let storage = RwLock::new(storage);
        let mut last_applied = 0;

        let delete = Message::replicate_delete(1, b"k".to_vec());
        Follower::process_replication(&storage, &mut last_applied, replication(delete)).unwrap();

        let get = Message::request_get(b"k".to_vec());
        assert_eq!(
            Follower::process_request(&storage, request(get)),
            Message::response_not_found()
        );
    }

    #[test]
    fn replicated_delete_missing_key_succeeds() {
        let (_log, mut storage) = TestLog::create();
        storage.put("other", "original").unwrap();
        let storage = RwLock::new(storage);
        let mut last_applied = 0;

        let delete = Message::replicate_delete(1, b"missing".to_vec());
        Follower::process_replication(&storage, &mut last_applied, replication(delete)).unwrap();

        assert_eq!(
            Follower::process_request(&storage, request(Message::request_get(b"missing".to_vec()))),
            Message::response_not_found()
        );
        assert_eq!(
            Follower::process_request(&storage, request(Message::request_get(b"other".to_vec()))),
            Message::response_value(b"original".to_vec())
        );
    }

    #[test]
    fn replication_missing_operation_returns_error() {
        let (_log, storage) = TestLog::create();
        let storage = RwLock::new(storage);
        let mut last_applied = 0;
        let replicate = Replicate {
            sequence_number: 1,
            operation: None,
        };

        let error =
            Follower::process_replication(&storage, &mut last_applied, replicate).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
    }

    #[test]
    fn rejects_replication_from_client() -> io::Result<()> {
        let (_log, storage) = TestLog::create();
        let storage = RwLock::new(storage);
        let (mut client, stream) = connected_pair()?;
        client.send(&Message::replicate_put(1, b"k".to_vec(), b"v".to_vec()))?;

        let error = Follower::handle_client(&storage, Connection::new(stream)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert_eq!(client.receive()?, None);
        assert_eq!(storage.read().unwrap().get("k")?, None);
        Ok(())
    }

    #[test]
    fn rejects_client_request_from_leader() -> io::Result<()> {
        let (_log, storage) = TestLog::create();
        let storage = RwLock::new(storage);
        let (mut leader, stream) = connected_pair()?;
        leader.send(&Message::request_put(b"k".to_vec(), b"v".to_vec()))?;

        let error = Follower::handle_leader(&storage, Connection::new(stream)).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert!(matches!(
            leader.receive()?.and_then(|message| message.payload),
            Some(Payload::Subscribe(_))
        ));
        assert_eq!(leader.receive()?, None);
        assert_eq!(storage.read().unwrap().get("k")?, None);
        Ok(())
    }

    #[test]
    fn next_sequence_increments_last_applied() {
        let (_log, storage) = TestLog::create();
        let storage = RwLock::new(storage);
        let mut last_applied = 0;

        let put = Message::replicate_put(1, b"k".to_vec(), b"v".to_vec());
        let ack =
            Follower::process_replication(&storage, &mut last_applied, replication(put)).unwrap();

        assert_eq!(last_applied, 1);
        assert_eq!(ack, Message::ack(1));
        assert_eq!(
            storage.read().unwrap().get("k").unwrap(),
            Some(b"v".to_vec())
        );
    }

    #[test]
    fn duplicate_sequence_ignored() {
        let (_log, storage) = TestLog::create();
        let storage = RwLock::new(storage);
        let mut last_applied = 0;

        let put = Message::replicate_put(1, b"k".to_vec(), b"v".to_vec());
        Follower::process_replication(&storage, &mut last_applied, replication(put.clone()))
            .unwrap();
        let ack =
            Follower::process_replication(&storage, &mut last_applied, replication(put)).unwrap();

        assert_eq!(last_applied, 1);
        assert_eq!(ack, Message::ack(1));
    }

    #[test]
    fn older_duplicate_cannot_overwrite() {
        let (_log, storage) = TestLog::create();
        let storage = RwLock::new(storage);
        let mut last_applied = 0;

        let put1 = Message::replicate_put(1, b"a".to_vec(), b"1".to_vec());
        let put2 = Message::replicate_put(2, b"a".to_vec(), b"2".to_vec());
        let put3 = Message::replicate_put(1, b"a".to_vec(), b"1".to_vec());

        let ack1 =
            Follower::process_replication(&storage, &mut last_applied, replication(put1)).unwrap();
        let ack2 =
            Follower::process_replication(&storage, &mut last_applied, replication(put2)).unwrap();
        let ack3 =
            Follower::process_replication(&storage, &mut last_applied, replication(put3)).unwrap();

        assert_eq!(ack1, Message::ack(1));
        assert_eq!(ack2, Message::ack(2));
        assert_eq!(ack3, Message::ack(2));
        assert_eq!(last_applied, 2);
        assert_eq!(
            storage.read().unwrap().get("a").unwrap(),
            Some(b"2".to_vec())
        );
    }

    #[test]
    fn sequence_gap_returns_error() {
        let (_log, storage) = TestLog::create();
        let storage = RwLock::new(storage);
        let mut last_applied = 0;

        let put = Message::replicate_put(2, b"a".to_vec(), b"1".to_vec());
        let error = Follower::process_replication(&storage, &mut last_applied, replication(put))
            .unwrap_err();

        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert_eq!(last_applied, 0);
        let get = Message::request_get(b"a".to_vec());
        assert_eq!(
            Follower::process_request(&storage, request(get)),
            Message::response_not_found()
        );
    }

    #[test]
    fn failed_storage_does_not_update_last_applied() {
        let (_log, storage) = TestLog::create();
        let storage = RwLock::new(storage);
        let mut last_applied = 0;

        let put = Message::replicate_put(1, b"a".to_vec(), vec![0; 10000]);
        let error = Follower::process_replication(&storage, &mut last_applied, replication(put))
            .unwrap_err();

        assert_eq!(error.kind(), ErrorKind::InvalidInput);
        assert_eq!(last_applied, 0);
    }
}
