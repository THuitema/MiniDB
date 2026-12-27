use std::io;
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;
use crate::network::{Connection, Message, ResponseResult, Payload};
pub struct Client {
    addr: SocketAddr
}

impl Client {
    pub fn new(addr: SocketAddr) -> Self {
        Self { addr }
    }

    pub fn get(&self, key: impl Into<Vec<u8>>) -> io::Result<Option<Vec<u8>>> {
        let message = Message::request_get(key.into());

        match self.execute(message)? {
            ResponseResult::Value(value) => Ok(Some(value.value)),
            ResponseResult::NotFound(_) => Ok(None),
            ResponseResult::Error(e) => Err(io::Error::other(e.message)),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unexpected response to Get",
            )),
        }
    }

    pub fn put(&self, key: impl Into<Vec<u8>>, value: impl Into<Vec<u8>>) -> io::Result<()> {
        let message = Message::request_put(key.into(), value.into());

        match self.execute(message)? {
            ResponseResult::Success(_) => Ok(()),
            ResponseResult::Error(e) => Err(io::Error::other(e.message)),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unexpected response to Put",
            )),
        }
    }

    pub fn delete(&self, key: impl Into<Vec<u8>>) -> io::Result<Option<Vec<u8>>> {
        let message = Message::request_delete(key.into());

        match self.execute(message)? {
            ResponseResult::Value(value) => Ok(Some(value.value)),
            ResponseResult::NotFound(_) => Ok(None),
            ResponseResult::Error(e) => Err(io::Error::other(e.message)),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unexpected response to Delete",
            )),
        }
    }

    // Send request and return result from a valid response
    fn execute(&self, request: Message) -> io::Result<ResponseResult> {
        let stream = TcpStream::connect(self.addr)?;
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;

        let mut node = Connection::new(stream);
        
        node.send(&request)?;

        let response = node.receive()?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Server disconnected before responding",
            )
        })?;

        match response.payload {
            Some(Payload::Response(response)) => {
                response.result.ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Invalid response"
                    )
                })
            },
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Expected a response message from server",
            )),
        }
    }
}