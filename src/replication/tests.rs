use super::{Follower, Leader};
use crate::network::{ClientRequest, Message, Payload};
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

mod leader {
    use super::*;

    #[test]
    fn put_returns_success() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);
        let put = Message::request_put(b"k".to_vec(), b"v".to_vec());

        assert_eq!(
            leader.process_request(request(put)),
            Message::response_success()
        );
        assert_eq!(
            leader.process_request(request(Message::request_get(b"k".to_vec()))),
            Message::response_value(b"v".to_vec())
        );
    }

    #[test]
    fn get_existing_key_returns_value() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);

        let put = Message::request_put(b"k".to_vec(), b"v".to_vec());
        assert_eq!(
            leader.process_request(request(put)),
            Message::response_success()
        );

        let get = Message::request_get(b"k".to_vec());
        assert_eq!(
            leader.process_request(request(get)),
            Message::response_value(b"v".to_vec())
        );
    }

    #[test]
    fn get_missing_key_returns_not_found() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);
        let get = Message::request_get(b"missing".to_vec());

        assert_eq!(
            leader.process_request(request(get)),
            Message::response_not_found()
        );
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
        assert_eq!(
            leader.process_request(request(get)),
            Message::response_value(b"v2".to_vec())
        );
    }

    #[test]
    fn delete_existing_key_returns_value() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);
        let put = Message::request_put(b"k".to_vec(), b"v".to_vec());
        leader.process_request(request(put));

        let delete = Message::request_delete(b"k".to_vec());
        
        assert_eq!(
            leader.process_request(request(delete)),
            Message::response_value(b"v".to_vec())
        );
    }

    #[test]
    fn delete_missing_key_returns_not_found() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);
        
        let delete = Message::request_delete(b"k".to_vec());
        assert_eq!(
            leader.process_request(request(delete)),
            Message::response_not_found()
        );

        let get = Message::request_get(b"k".to_vec());
        assert_eq!(
            leader.process_request(request(get)),
            Message::response_not_found()
        );
    }

    #[test]
    fn invalid_request_returns_error() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);
        
        let request = ClientRequest { operation: None };
        assert_eq!(
            leader.process_request(request),
            Message::response_error("Invalid request".to_string())
        );
    }
}

mod follower {
    use super::*;

    fn assert_write_rejected(write: Message) {
        let (_log, mut storage) = TestLog::create();
        storage.put("k", "original").unwrap();
        let mut follower = Follower::new(storage);

        assert_eq!(
            follower.process_request(request(write)),
            Message::response_error("Follower node is read-only".to_string())
        );
        assert_eq!(
            follower.process_request(request(Message::request_get(b"k".to_vec()))),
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
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);

        let put = Message::request_put(b"k".to_vec(), b"v".to_vec());
        assert_eq!(
            leader.process_request(request(put)),
            Message::response_success()
        );

        let get = Message::request_get(b"k".to_vec());
        assert_eq!(
            leader.process_request(request(get)),
            Message::response_value(b"v".to_vec())
        );
    }

    #[test]
    fn get_missing_key_returns_not_found() {
        let (_log, storage) = TestLog::create();
        let mut leader = Leader::new(storage);
        let get = Message::request_get(b"missing".to_vec());

        assert_eq!(
            leader.process_request(request(get)),
            Message::response_not_found()
        );
    }
}
