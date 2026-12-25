use proto::{Message, Subscribe, Replicate, Ack, Put, Delete};
use proto::message::Payload;
use proto::replicate::Operation;

pub(super) mod proto {
    include!(concat!(env!("OUT_DIR"), "/replication.rs"));
}

impl Message {
    pub fn subscribe(last_applied: u64) -> Self {
        Message { payload: Some(Payload::Subscribe(Subscribe { last_applied })) }
    }

    pub fn ack(sequence_number: u64) -> Self {
        Message { payload: Some(Payload::Ack(Ack { sequence_number })) }
    }

    pub fn replicate_put(sequence_number: u64, key: Vec<u8>, value: Vec<u8>) -> Self {
        let op = Operation::Put(Put { key, value });
        Message { payload: Some(Payload::Replicate(Replicate { sequence_number, operation: Some(op) })) }
    }

    pub fn replicate_delete(sequence_number: u64, key: Vec<u8>) -> Self {
        let op = Operation::Delete(Delete { key });
        Message { payload: Some(Payload::Replicate(Replicate { sequence_number, operation: Some(op) })) }
    }
}
