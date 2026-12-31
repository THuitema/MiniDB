use super::protocol::proto;
use prost::Message;
use std::{
    io::{self, ErrorKind, Read, Write},
    net::{Shutdown, TcpStream},
};

const LEN_BYTES: usize = 4;
const HEADER_LEN: usize = LEN_BYTES;
const MAX_BYTES: usize = 4096;
const MAX_PAYLOAD_BYTES: usize = 2 * MAX_BYTES + 32;

// Interface for sending and receiving protobuf messages over a generic stream (e.g. TcpStream)
pub struct Connection<S> {
    stream: S,
}

impl<S: Read + Write> Connection<S> {
    pub fn new(stream: S) -> Self {
        Self { stream }
    }

    // Attempts to send message to node, prefixing payload with its length
    pub fn send(&mut self, message: &proto::Message) -> io::Result<()> {
        let payload_len = message.encoded_len();

        if payload_len > MAX_PAYLOAD_BYTES {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "message exceeds size limit",
            ));
        }

        let mut bytes = Vec::with_capacity(HEADER_LEN + payload_len);
        bytes.extend_from_slice(&(payload_len as u32).to_le_bytes());
        message.encode(&mut bytes).unwrap();

        self.stream.write_all(&bytes)
    }

    pub fn receive(&mut self) -> io::Result<Option<proto::Message>> {
        let mut header = [0u8; HEADER_LEN];
        match self.stream.read_exact(&mut header[..1]) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        }

        self.stream.read_exact(&mut header[1..])?;

        let payload_len = u32::from_le_bytes(header) as usize;

        if payload_len > MAX_PAYLOAD_BYTES {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "message exceeds size limit",
            ));
        }

        let mut payload = vec![0u8; payload_len];
        self.stream.read_exact(&mut payload)?;

        let message = Message::decode(payload.as_slice())
            .map_err(|e| io::Error::new(ErrorKind::InvalidData, e))?;

        Ok(Some(message))
    }
}

impl Connection<TcpStream> {
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self::new(self.stream.try_clone()?))
    }

    pub fn remove_read_timeout(&self) -> io::Result<()> {
        self.stream.set_read_timeout(None)
    }

    pub fn shutdown(&self) -> io::Result<()> {
        self.stream.shutdown(Shutdown::Both)
    }
}
