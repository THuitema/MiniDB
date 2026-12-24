use std::net::SocketAddr;
use std::io;
use crate::storage::Storage;

pub struct Follower {
    storage: Storage,
}

impl Follower {
    pub fn new(storage: Storage) -> Self {
        Self { storage }
    }

    pub fn run(&mut self, leader_addr: SocketAddr) -> io::Result<()> {
        Ok(())
    }
}