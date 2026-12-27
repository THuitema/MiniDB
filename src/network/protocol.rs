use proto::client_response::Result;
use proto::message::Payload;
use proto::replicate::Operation;
use proto::{Ack, ClientRequest, ClientResponse, Delete, Message, Put, Replicate, Subscribe};

use crate::network::protocol::proto::client_request;

pub(super) mod proto {
    include!(concat!(env!("OUT_DIR"), "/replication.rs"));
}

impl Message {
    pub fn subscribe(last_applied: u64) -> Self {
        Message {
            payload: Some(Payload::Subscribe(Subscribe { last_applied })),
        }
    }

    pub fn ack(sequence_number: u64) -> Self {
        Message {
            payload: Some(Payload::Ack(Ack { sequence_number })),
        }
    }

    pub fn replicate_put(sequence_number: u64, key: Vec<u8>, value: Vec<u8>) -> Self {
        let op = Operation::Put(Put { key, value });
        Message {
            payload: Some(Payload::Replicate(Replicate {
                sequence_number,
                operation: Some(op),
            })),
        }
    }

    pub fn replicate_delete(sequence_number: u64, key: Vec<u8>) -> Self {
        let op = Operation::Delete(Delete { key });
        Message {
            payload: Some(Payload::Replicate(Replicate {
                sequence_number,
                operation: Some(op),
            })),
        }
    }

    pub fn request_get(key: Vec<u8>) -> Self {
        let op = client_request::Operation::Get(proto::Get { key });
        Message {
            payload: Some(Payload::Request(ClientRequest {
                operation: Some(op),
            })),
        }
    }

    pub fn request_put(key: Vec<u8>, value: Vec<u8>) -> Self {
        let op = client_request::Operation::Put(proto::Put { key, value });
        Message {
            payload: Some(Payload::Request(ClientRequest {
                operation: Some(op),
            })),
        }
    }

    pub fn request_delete(key: Vec<u8>) -> Self {
        let op = client_request::Operation::Delete(proto::Delete { key });
        Message {
            payload: Some(Payload::Request(ClientRequest {
                operation: Some(op),
            })),
        }
    }

    pub fn response_success() -> Self {
        let result = Result::Success(proto::Success {});
        Message {
            payload: Some(Payload::Response(ClientResponse {
                result: Some(result),
            })),
        }
    }

    pub fn response_value(value: Vec<u8>) -> Self {
        let result = Result::Value(proto::Value { value });
        Message {
            payload: Some(Payload::Response(ClientResponse {
                result: Some(result),
            })),
        }
    }

    pub fn response_not_found() -> Self {
        let result = Result::NotFound(proto::NotFound {});
        Message {
            payload: Some(Payload::Response(ClientResponse {
                result: Some(result),
            })),
        }
    }

    pub fn response_error(message: String) -> Self {
        let result = Result::Error(proto::Error { message });
        Message {
            payload: Some(Payload::Response(ClientResponse {
                result: Some(result),
            })),
        }
    }
}
