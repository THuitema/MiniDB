use std::io;
use std::net::{TcpListener, TcpStream, SocketAddr};
use std::time::Duration;
use crate::storage::Storage;
use crate::network::{ClientRequest, Connection, Message, Operation, Payload};

pub struct Leader {
    storage: Storage,
    followers: Vec<Connection<TcpStream>>
}

impl Leader {
    pub fn new(storage: Storage) -> Self {
        Self { storage, followers: Vec::new() }
    }

    // Listen for incoming connections from followers and requests from clients
    pub fn run(&mut self, addr: SocketAddr) -> io::Result<()> {
        let listener = TcpListener::bind(addr)?;

        println!("Listening on {addr}");

        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    if let Err(e) = self.handle_connection(stream) {
                        eprintln!("Connection error: {e}");
                    }
                },
                Err(e) => {
                    eprintln!("Failed to accept connection: {e}");
                }
            }
        }
        Ok(())
    }

    fn handle_connection(&mut self, stream: TcpStream) -> io::Result<()> {
        stream.set_read_timeout(Some(Duration::from_secs(5)))?;
        stream.set_write_timeout(Some(Duration::from_secs(5)))?;

        let mut connection = Connection::new(stream);
        let message = connection.receive()?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "peer disconnected before subscribing",
            )
        })?;

        match message.payload {
            Some(Payload::Subscribe(subscribe)) => {
                self.add_follower(connection, subscribe.last_applied);
                Ok(())
            },
            Some(Payload::Request(request)) => {
                self.handle_client(&mut connection, request)
            },
            _ => {
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "unexpected payload received",
                ))
            }                       
        }
    }

    fn handle_client(&mut self, connection: &mut Connection<TcpStream>, request: ClientRequest) -> io::Result<()> {
        let response = self.process_request(request);
        connection.send(&response)
    }

    fn process_request(&mut self, request: ClientRequest) -> Message {
        match request.operation {
            Some(Operation::Get(get)) => {
                match self.get(get.key) {
                    Ok(Some(value)) => Message::response_value(value),
                    Ok(None) => Message::response_not_found(),
                    Err(e) => Message::response_error(e.to_string())
                }
            },
            Some(Operation::Put(put)) => {
                match self.put(put.key, put.value) {
                    Ok(()) => Message::response_success(),
                    Err(e) => Message::response_error(e.to_string())
                }
            },
            Some(Operation::Delete(delete)) => {
                match self.delete(delete.key) {
                    Ok(Some(value)) => Message::response_value(value),
                    Ok(None) => Message::response_not_found(),
                    Err(e) => Message::response_error(e.to_string())
                }
            }
            None => {
                Message::response_error("Invalid request".to_string())
            }
        }
    }

    fn get(&mut self, key: impl AsRef<[u8]>) -> io::Result<Option<Vec<u8>>> {
        self.storage.get(key)
    }

    fn put(&mut self, key: impl Into<Vec<u8>>, value: impl AsRef<[u8]>) -> io::Result<()> {
        self.storage.put(key, value)
        // TODO: replicate
    }

    fn delete(&mut self, key: impl AsRef<[u8]>) -> io::Result<Option<Vec<u8>>> {
        self.storage.delete(key)
        // TODO: replicate
    }

    // Save follower and catch them up to current storage state
    fn add_follower(&mut self, connection: Connection<TcpStream>, last_applied: u64) {
        self.followers.push(connection);
        println!("Added follower with last applied={last_applied}");

        // TODO: Catch up the follower
    }
}