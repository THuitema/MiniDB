use std::io;
use std::net::{TcpListener, TcpStream, SocketAddr};
use crate::storage::Storage;
use crate::network::{Connection, Payload};

pub struct Leader {
    storage: Storage,
    followers: Vec<Connection<TcpStream>>
}

impl Leader {
    pub fn new(storage: Storage) -> Self {
        Self { storage, followers: Vec::new() }
    }

    // Listen for incoming connections from followers
    pub fn run(&mut self, addr: SocketAddr) -> io::Result<()> {
        let listener = TcpListener::bind(addr)?;

        println!("Listening on {addr}");

        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    if let Err(e) = self.add_follower(stream) {
                        eprintln!("Failed to add follower: {e}")
                    }
                },
                Err(e) => {
                    eprintln!("Failed to accept connection: {e}")
                }
            }
        }
        Ok(())
    }

    // Receive and validate subscribe message from stream
    fn add_follower(&mut self, stream: TcpStream) -> io::Result<()> {
        let follower_addr = stream.peer_addr()?;
        let mut connection = Connection::new(stream);

        let message = connection.receive()?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "follower disconnected before subscribing",
            )
        })?;

        match message.payload {
            Some(Payload::Subscribe(subscribe)) => {
                self.followers.push(connection);
                println!(
                    "Added follower {follower_addr} with last applied={}", 
                    subscribe.last_applied
                );
            },
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "expected Subscribe message",
                ))
            }
        }

        Ok(())
    }
}