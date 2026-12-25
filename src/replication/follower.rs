use std::net::{SocketAddr, TcpStream};
use std::io;
use crate::storage::Storage;
use crate::network::{Connection, Message};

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

        while let Some(message) = leader.receive()? {
            match message.payload {
                _ => {
                    println!("Unimplemented!");
                }
            }
        }

        println!("Leader disconnected");

        Ok(())
    }
}