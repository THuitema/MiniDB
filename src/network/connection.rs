use super::protocol::proto;
use std::io;
use std::net::TcpStream;

pub struct Connection {
    stream: TcpStream,
}

impl Connection {
    pub fn new(stream: TcpStream) -> Self {
        Self { stream }
    }

    pub fn send(&mut self, message: &proto::Message) -> io::Result<()> {
        todo!()
    }

    pub fn receive(&mut self) -> io::Result<Option<proto::Message>> {
        todo!()
    }
}
