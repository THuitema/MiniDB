use crate::network::{ClientRequest, Connection, Message, Operation, Payload};
use crate::storage::Storage;
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub struct Leader {
    storage: Storage,
    followers: Vec<FollowerState>,
    sequence_num: u64,
}

struct FollowerState {
    connection: Connection<TcpStream>,
    last_sent: u64,
    last_acknowledged: Arc<AtomicU64>,
    listener_handle: Option<JoinHandle<io::Result<()>>>,
}

impl FollowerState {
    // Spawns thread to listen for ACKs from follower
    fn new(connection: Connection<TcpStream>, last_applied: u64) -> io::Result<Self> {
        let last_acknowledged = Arc::new(AtomicU64::new(last_applied));
        let reader = connection.try_clone()?;
        let last_acknowledged_clone = Arc::clone(&last_acknowledged);

        // Spawn ACK listener thread
        let listener_handle =
            thread::spawn(move || Self::ack_listener(reader, last_acknowledged_clone));

        Ok(Self {
            connection,
            last_sent: last_applied,
            last_acknowledged,
            listener_handle: Some(listener_handle),
        })
    }

    fn ack_listener(
        mut connection: Connection<TcpStream>,
        last_acknowledged: Arc<AtomicU64>,
    ) -> io::Result<()> {
        while let Some(message) = connection.receive()? {
            match message.payload {
                // Store greatest acknowledgement received so we don't regress
                Some(Payload::Ack(ack)) => {
                    last_acknowledged.fetch_max(ack.sequence_number, Ordering::Relaxed);
                }
                _ => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Unsupported message",
                    ));
                }
            }
        }

        Ok(())
    }

    // Returns the difference between the leader's sequence number and the follower's highest ACK
    // Returns None when follower's highest ACK > leader's sequence number since it is an invalid state
    fn replication_lag(&self, leader_sequence: u64) -> Option<u64> {
        let last_ack = self.last_acknowledged.load(Ordering::Relaxed);
        leader_sequence.checked_sub(last_ack)
    }
}

impl Drop for FollowerState {
    fn drop(&mut self) {
        match self.connection.shutdown() {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::NotConnected => {}
            Err(e) => {
                eprintln!("Unexpected error in connection shutdown: {e}");
                return;
            }
        };

        if let Some(handle) = self.listener_handle.take() {
            match handle.join() {
                Ok(Ok(())) => {}
                Ok(Err(e)) => eprintln!("Error in ACK listener: {e}"),
                Err(_) => eprintln!("ACK listener panicked"),
            }
        }
    }
}

pub(super) struct RequestOutcome {
    pub(super) response: Message,
    pub(super) replication: Option<Message>,
}

impl RequestOutcome {
    fn response(response: Message) -> Self {
        Self {
            response,
            replication: None,
        }
    }

    fn with_replication(response: Message, replication: Message) -> Self {
        Self {
            response,
            replication: Some(replication),
        }
    }

    fn not_found() -> Self {
        Self::response(Message::response_not_found())
    }

    fn error(message: impl ToString) -> Self {
        Self::response(Message::response_error(message.to_string()))
    }
}

impl Leader {
    pub fn new(storage: Storage) -> Self {
        Self {
            storage,
            followers: Vec::new(),
            sequence_num: 0,
        }
    }

    // Listen for incoming connections from followers and requests from clients
    pub fn run(&mut self, addr: SocketAddr) -> io::Result<()> {
        let listener = TcpListener::bind(addr)?;

        println!("Listening on {}", listener.local_addr()?);

        for stream in listener.incoming() {
            match stream {
                Ok(stream) => {
                    if let Err(e) = self.handle_connection(stream) {
                        eprintln!("Connection error: {e}");
                    }
                }
                Err(e) => {
                    eprintln!("Failed to accept connection: {e}");
                }
            }
        }
        Ok(())
    }

    pub(super) fn handle_connection(&mut self, stream: TcpStream) -> io::Result<()> {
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
                connection.remove_read_timeout()?; // since there may be no replicas to send
                self.add_follower(connection, subscribe.last_applied)
            }
            Some(Payload::Request(request)) => self.handle_client(&mut connection, request),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unexpected payload received",
            )),
        }
    }

    // Process request and attempt to send response before any replication if necessary
    fn handle_client(
        &mut self,
        connection: &mut Connection<TcpStream>,
        request: ClientRequest,
    ) -> io::Result<()> {
        let outcome = self.process_request(request);

        let result = connection.send(&outcome.response);

        if let Some(message) = outcome.replication {
            self.replicate(message);
        }

        result
    }

    pub(super) fn process_request(&mut self, request: ClientRequest) -> RequestOutcome {
        match request.operation {
            Some(Operation::Get(get)) => self.process_get(get.key),
            Some(Operation::Put(put)) => self.process_put(put.key, put.value),
            Some(Operation::Delete(delete)) => self.process_delete(delete.key),
            None => RequestOutcome::error("Invalid request"),
        }
    }

    // Respond with value if found
    // No replication
    fn process_get(&mut self, key: Vec<u8>) -> RequestOutcome {
        match self.storage.get(key) {
            Ok(Some(value)) => RequestOutcome::response(Message::response_value(value)),
            Ok(None) => RequestOutcome::not_found(),
            Err(e) => RequestOutcome::error(e),
        }
    }

    // Respond with success and replication message if written successfully
    fn process_put(&mut self, key: Vec<u8>, value: Vec<u8>) -> RequestOutcome {
        match self.storage.put(key.clone(), &value) {
            Ok(()) => RequestOutcome::with_replication(
                Message::response_success(),
                Message::replicate_put(self.next_sequence_num(), key, value),
            ),
            Err(e) => RequestOutcome::error(e),
        }
    }

    // Respond with value and replication message if deleted successfully
    fn process_delete(&mut self, key: Vec<u8>) -> RequestOutcome {
        match self.storage.delete(&key) {
            Ok(Some(value)) => RequestOutcome::with_replication(
                Message::response_value(value),
                Message::replicate_delete(self.next_sequence_num(), key),
            ),
            Ok(None) => RequestOutcome::not_found(),
            Err(e) => RequestOutcome::error(e),
        }
    }

    // Attempt to replicate message to each follower
    // If a send fails, the follower is dropped
    fn replicate(&mut self, message: Message) {
        self.followers.retain_mut(|follower| {
            // Follower thread closed
            if follower
                .listener_handle
                .as_ref()
                .is_none_or(JoinHandle::is_finished)
            {
                return false;
            }

            // Follower acknowledged a sequence number higher than what the leader has sent
            if follower.replication_lag(self.sequence_num).is_none() {
                return false;
            }

            match follower.connection.send(&message) {
                Ok(()) => {
                    follower.last_sent = self.sequence_num;
                    true
                }
                Err(e) => {
                    eprintln!("Error replicating to a follower: {e}");
                    false
                }
            }
        });
    }

    // Save follower and catch them up to current storage state
    fn add_follower(
        &mut self,
        connection: Connection<TcpStream>,
        last_acknowledged: u64,
    ) -> io::Result<()> {
        if last_acknowledged > self.sequence_num {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "follower claims to acknowledge operations beyond leader's sequence number",
            ));
        }

        let state = FollowerState::new(connection, last_acknowledged)?;

        self.followers.push(state);
        println!("Added follower with last applied={last_acknowledged}");

        // TODO: if follower's last_acknowledged < leader's sequence_num, catch up the follower
        Ok(())
    }

    fn next_sequence_num(&mut self) -> u64 {
        self.sequence_num += 1;
        self.sequence_num
    }
}

#[cfg(test)]
pub(super) fn replication_lag(leader_sequence: u64, last_sent: u64, last_ack: u64) -> Option<u64> {
    let (connection, _peer) = super::tests::connected_pair().unwrap();
    let follower = FollowerState {
        connection,
        last_sent,
        last_acknowledged: Arc::new(AtomicU64::new(last_ack)),
        listener_handle: None,
    };
    follower.replication_lag(leader_sequence)
}

#[cfg(test)]
pub(super) fn run_ack_listener(connection: Connection<TcpStream>) -> io::Result<u64> {
    let last_acknowledged = Arc::new(AtomicU64::new(0));
    FollowerState::ack_listener(connection, Arc::clone(&last_acknowledged))?;
    Ok(last_acknowledged.load(Ordering::Relaxed))
}
