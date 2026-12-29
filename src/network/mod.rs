mod connection;
mod protocol;

pub(crate) use connection::Connection;

pub(crate) use protocol::proto::{
    ClientRequest, Message, Replicate, client_request::Operation,
    client_response::Result as ResponseResult, message::Payload,
    replicate::Operation as ReplicationOperation,
};

#[cfg(test)]
mod tests;
