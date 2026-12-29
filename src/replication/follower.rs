use crate::network::{
    ClientRequest, Connection, Message, Operation, Payload, Replicate, ReplicationOperation,
};
use crate::storage::Storage;
use std::io;
use std::net::{SocketAddr, TcpStream};

pub struct Follower {
    storage: Storage,
}

impl Follower {
    pub fn new(storage: Storage) -> Self {
        Self { storage }
    }

    // Subscribe to leader then listen for messages
    pub fn run(&mut self, leader_addr: SocketAddr) -> io::Result<()> {
        let stream = TcpStream::connect(leader_addr)?;
        let mut leader = Connection::new(stream);

        let message = Message::subscribe(0);
        leader.send(&message)?;

        println!("Subscribed to leader!");

        // TODO: listen for incoming connections from clients so they can read data

        while let Some(message) = leader.receive()? {
            if let Err(e) = self.handle_message(&mut leader, message) {
                eprintln!("Error processing message from leader: {e}");
            }
        }

        println!("Leader disconnected");

        Ok(())
    }

    fn handle_message(
        &mut self,
        connection: &mut Connection<TcpStream>,
        message: Message,
    ) -> io::Result<()> {
        match message.payload {
            Some(Payload::Request(request)) => self.handle_client(connection, request),
            Some(Payload::Replicate(replicate)) => self.handle_replication(replicate),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unsupported message",
            )),
        }
    }

    fn handle_client(
        &mut self,
        connection: &mut Connection<TcpStream>,
        request: ClientRequest,
    ) -> io::Result<()> {
        let response = self.process_request(request);
        connection.send(&response)
    }

    pub(super) fn process_request(&mut self, request: ClientRequest) -> Message {
        match request.operation {
            Some(Operation::Get(get)) => match self.get(get.key) {
                Ok(Some(value)) => Message::response_value(value),
                Ok(None) => Message::response_not_found(),
                Err(e) => Message::response_error(e.to_string()),
            },
            Some(Operation::Put(_)) | Some(Operation::Delete(_)) => {
                Message::response_error("Follower node is read-only".to_string())
            }
            _ => Message::response_error("Invalid request".to_string()),
        }
    }

    fn handle_replication(&mut self, replicate: Replicate) -> io::Result<()> {
        match replicate.operation {
            Some(ReplicationOperation::Put(put)) => self.storage.put(put.key, put.value),
            Some(ReplicationOperation::Delete(delete)) => {
                self.storage.delete(delete.key)?;
                Ok(())
            }
            None => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Missing replication operation",
            )),
        }
    }

    // Warning: follower relies on leader for up-to-date information, so this may return stale data or nothing at all
    fn get(&mut self, key: impl AsRef<[u8]>) -> io::Result<Option<Vec<u8>>> {
        self.storage.get(key)
    }
}
