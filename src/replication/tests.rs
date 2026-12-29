use super::{Follower, Leader};
use crate::network::{ClientRequest, Message, Payload, Replicate};
use crate::storage::Storage;
use std::path::PathBuf;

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

    #[test]
    fn put_returns_success() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);
        let put = Message::request_put(b"k".to_vec(), b"v".to_vec());

        let outcome = leader.process_request(request(put));
        assert_eq!(outcome.response, Message::response_success());
        assert_eq!(
            outcome.replication,
            Some(Message::replicate_put(0, b"k".to_vec(), b"v".to_vec()))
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
            Some(Message::replicate_put(0, b"k".to_vec(), b"v".to_vec()))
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
            Some(Message::replicate_delete(0, b"k".to_vec()))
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
}

mod follower {
    use super::*;
    use crate::network::Connection;
    use std::io;
    use std::net::{TcpListener, TcpStream};
    use std::sync::RwLock;
    use std::time::Duration;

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
        let put = Message::replicate_put(0, b"k".to_vec(), b"v".to_vec());

        Follower::process_replication(&storage, replication(put)).unwrap();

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

        let put = Message::replicate_put(0, b"k".to_vec(), b"v2".to_vec());
        Follower::process_replication(&storage, replication(put)).unwrap();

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

        let delete = Message::replicate_delete(0, b"k".to_vec());
        Follower::process_replication(&storage, replication(delete)).unwrap();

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

        let delete = Message::replicate_delete(0, b"missing".to_vec());
        Follower::process_replication(&storage, replication(delete)).unwrap();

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
        let replicate = Replicate {
            sequence_number: 0,
            operation: None,
        };

        let error = Follower::process_replication(&storage, replicate).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    }
}
