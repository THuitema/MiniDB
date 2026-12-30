use crate::network::{
    ClientRequest, Connection, Message, Operation, Payload, Replicate, ReplicationOperation,
};
use crate::storage::Storage;
use std::io;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, RwLock};
use std::thread;
use std::time::Duration;

const CLIENT_TIMEOUT: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(10);

pub struct Follower {
    storage: Arc<RwLock<Storage>>,
}

impl Follower {
    pub fn new(storage: Storage) -> Self {
        Self {
            storage: Arc::new(RwLock::new(storage)),
        }
    }

    // Subscribe to leader then listen for messages
    pub fn run(&self, addr: SocketAddr, leader_addr: SocketAddr) -> io::Result<()> {
        let listener = TcpListener::bind(addr)?;
        listener.set_nonblocking(true)?;

        println!("Listening on {}", listener.local_addr()?);

        let stream = TcpStream::connect(leader_addr)?;
        let leader = Connection::new(stream);
        let storage = Arc::clone(&self.storage);

        // Spawn leader thread
        let leader_handle = thread::spawn(move || Self::handle_leader(&storage, leader));

        // Listen for client connections while checking if leader thread has terminated
        loop {
            if leader_handle.is_finished() {
                // Retrieve leader thread's result and exit
                return leader_handle
                    .join()
                    .map_err(|_| io::Error::other("Leader thread panicked"))?;
            }

            match listener.accept() {
                Ok((stream, addr)) => {
                    // Spawn client thread
                    let storage = Arc::clone(&self.storage);
                    thread::spawn(move || {
                        let result = Self::configure_client_connection(stream)
                            .and_then(|client| Self::handle_client(&storage, client));
                        if let Err(e) = result {
                            eprintln!("Client ({addr}) error: {e}");
                        }
                    });
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    // Sleep to free up CPU if there are no clients to accept
                    thread::sleep(POLL_INTERVAL);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
    }

    // Subscribe to leader, then listen for replication messages
    pub(super) fn handle_leader(
        storage: &RwLock<Storage>,
        mut connection: Connection<TcpStream>,
    ) -> io::Result<()> {
        let mut last_applied: u64 = 0;

        let message = Message::subscribe(last_applied);
        connection.send(&message)?;

        println!("Subscription sent to leader!");

        while let Some(message) = connection.receive()? {
            match message.payload {
                Some(Payload::Replicate(replicate)) => {
                    let response =
                        Self::process_replication(storage, &mut last_applied, replicate)?;
                    connection.send(&response)
                }
                _ => Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Unsupported message",
                )),
            }?;
        }

        println!("Leader disconnected");

        Ok(())
    }

    fn configure_client_connection(stream: TcpStream) -> io::Result<Connection<TcpStream>> {
        stream.set_nonblocking(false)?;
        let timeout = Some(CLIENT_TIMEOUT);
        stream.set_read_timeout(timeout)?;
        stream.set_write_timeout(timeout)?;

        Ok(Connection::new(stream))
    }

    // Receive message from client and send response
    pub(super) fn handle_client(
        storage: &RwLock<Storage>,
        mut connection: Connection<TcpStream>,
    ) -> io::Result<()> {
        let message = connection.receive()?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Client disconnected before sending a request",
            )
        })?;

        match message.payload {
            Some(Payload::Request(request)) => {
                let response = Self::process_request(storage, request);
                connection.send(&response)
            }
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unsupported message",
            )),
        }
    }

    pub(super) fn process_request(storage: &RwLock<Storage>, request: ClientRequest) -> Message {
        match request.operation {
            Some(Operation::Get(get)) => match Self::get(storage, get.key) {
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

    // Warning: follower relies on leader for up-to-date information, so this may return stale data or nothing at all
    fn get(storage: &RwLock<Storage>, key: impl AsRef<[u8]>) -> io::Result<Option<Vec<u8>>> {
        storage
            .read()
            .map_err(|_| io::Error::other("Storage lock poisoned"))?
            .get(key)
    }

    pub(super) fn process_replication(
        storage: &RwLock<Storage>,
        last_applied: &mut u64,
        replicate: Replicate,
    ) -> io::Result<Message> {
        // Cumulative ACK a previously-seen replication
        if replicate.sequence_number <= *last_applied {
            return Ok(Message::ack(*last_applied));
        }

        // Disconnect on a replication that skips the sequence number we expect
        if replicate.sequence_number > *last_applied + 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unexpected higher sequence number in replication message",
            ));
        }

        // Apply operation and ACK on the expected sequence number
        {
            let mut storage = storage
                .write()
                .map_err(|_| io::Error::other("Storage lock poisoned"))?;

            match replicate.operation {
                Some(ReplicationOperation::Put(put)) => {
                    storage.put(put.key, put.value)?;
                }
                Some(ReplicationOperation::Delete(delete)) => {
                    storage.delete(delete.key)?;
                }
                None => {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "Missing replication operation",
                    ));
                }
            };
        }

        *last_applied = replicate.sequence_number;
        Ok(Message::ack(*last_applied))
    }
}
