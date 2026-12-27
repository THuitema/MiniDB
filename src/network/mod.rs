mod protocol;
mod connection;

pub(crate) use connection::Connection;

pub(crate) use protocol::proto::{
    Message,
    message::Payload,
    ClientRequest,
    client_request::Operation
};

#[cfg(test)]
mod tests;