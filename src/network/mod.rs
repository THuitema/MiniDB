mod connection;
mod protocol;

pub(crate) use connection::Connection;

pub(crate) use protocol::proto::{
    ClientRequest, Message, client_request::Operation, client_response::Result as ResponseResult,
    message::Payload,
};

#[cfg(test)]
mod tests;
