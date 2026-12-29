# mini-db

A small key-value database written in Rust as a companion project to my reading of [Designing Data-Intensive Applications](https://dataintensive.net/).

The goal of this project is to explore database engine internals and distributed systems by implementing some of the concepts discussed in the book. 

## Feature Roadmap

### Storage Engine
- [x] Append-only log with in-memory hash index
- [x] Index reconstruction on startup
- [x] Single-file log compaction
- [ ] Multi-file LSM tree storage and compaction

### Replication
- [x] Leader nodes supporting get, put, and delete operations
- [x] Follower nodes supporting subscribe and get operations
- [x] Asynchronous single-leader replication
- [ ] Ordered replication with sequence numbers
- [ ] Follower recovery and catch-up

### Application
- [x] Interactive client shell that communicates to nodes via a TCP protocol
- [x] Concurrent client connections in follower nodes
- [ ] Concurrent client connections in leader node (currently sequential)

## Getting started
Requires Rust, Cargo, and the Protocol Buffers compiler (protoc).

### Start a leader
```sh
cargo run -- leader --db leader.log --addr 127.0.0.0:8000
```

The leader node receives all writes to the database from clients. After storing writes locally, it replicates them to its followers. 

### Start follower(s)
```sh
cargo run -- follower --db follower.log --addr 127.0.0.1:8001 --leader-addr 127.0.0.1:8080
```

Follower nodes can subscribe to a leader to replicate data and serve client read requests.

Note: each node must have its own `--db` file, and each follower's `--leader-addr` must match the leader's `--addr`.

### Start a client

In a separate terminal, run:

```sh
cargo run -- client --addr 127.0.0.1:8080
```

Use the interactive shell to read and modify data:

```sh
mini-db> put language Rust
OK
mini-db> get language
Rust
mini-db> put language Python
OK
mini-db> get language
Python
mini-db> delete language
Python
mini-db> get language
(not found)
mini-db> exit
```

| Command | Description |
|---|---|
| get [KEY] | Retrieve a value |
| put [KEY] [VALUE] | Insert or update a value |
| delete [KEY] | Delete a key and return its previous value |
| exit, quit | Exit the shell |

## Architecture
![System architecture](/miniDB_architecture.png)

### Replication
Leader and follow nodes both run local storage engines. Clients may read or write to leaders while only reading from followers. A leader node replicates each write to its followers by sending a Replicate message.

Currently, replication is asynchronous. If messages are lost or arrive out of order, followers' databases will drift from the leader.

### Network protocol
The client and database nodes communicate over TCP using Protocol Buffers. See [replication.proto](proto/replication.proto) for message definitions.

Each message is prefixed with its encoded length:
`<payload_len: u32><Protobuf Message>`

When a follower starts, it sends a Subscribe message to the leader so it gets registered for future replication messages.

Client requests contain a Get, Put, or Delete operation. The DB nodes respond with one of four possible results.

| Response | Description |
|---|---|
| Success | Write completed successfully |
| Value | Retrieved or deleted value |
| NotFound | Key does not exist |
| Error | Request could not be completed |

## Storage engine
The storage engine in `src/storage/` supports `get`, `put` and `delete`.

### Append-only log
This database engine writes key-value entries to disk. As the name suggests, entries are not overwritten. Instead, we append new records to the end of the log to reflect updates. Meanwhile, we maintain an in-memory hash index that maps a key to the byte offset and encoded length of its associated record on disk.

This storage strategy allows for crash recovery. If our process terminates, `open()` sequentially scans the log file on disk to rebuild the hash index.

We also detect data corruption by storing the CRC32 checksum of new records, and verifying them whenever they are retrieved from the log.

Since we don't overwrite or delete log entries, it's useful to occasionally go through and "clean up" unnecessary data. For example, if we put a record, update its value three times, then delete it, the log will continue to have five records that are no longer needed. We call `compact()` to scan through the file and replace it with a new log that only contains the last-updated entries that haven't been deleted. The hash index is also updated to reflect the adjusted byte offsets of the values.

An extension of this storage strategy which was not implemented here is to split the log across multiple files (segments) when too much data is in one file. This way, we can compact across all files, and merge ones together that have shrunk sufficiently in size.

API:
- `create(path)` - Creates an empty log and hash index.
- `open(path)` - Reopens existing data file and attempts to rebuild index. If any record fails to parse or has an invalid checksum, the whole operation fails.
- `get(key)` - Returns the value associated with key, if it exists.
- `put(key, value)` - Inserts key and value into the database and hash index, overwriting an existing value if the key has already been written (doesn't actually overwrite the value on disk).
- `delete(key)` -  "Removes" the key-value pair by appending a delete record to the log and removing the entry from the hash index. Returns the value if it exists.
- `compact()` - Replaces the log file and hash index by removing all old, redundant put and delete records.

### Record Format
We use Protocol Buffers to define the record format for put and delete records, generating useful code to encode and decode records. See [storage.proto](proto/storage.proto).

We wrap encoded protobuf messages with its length and checksum of the length and message:

`<crc32: u32><payload_len: u32><Protobuf Record>`

### Experiment: Finding the optimal compaction frequency
Given 1,000 unique keys and 10,000 random puts, how often should we call `compact()` to maximize write throughput while minimizing the log file size?

Run the experiment:
```sh
cargo run --release --example compaction
```

![Write Throughput](examples/compaction_write_throughput.png)
![Average and Peak File Size](examples/compaction_file_size.png)

It's clear from the graphs that as we compact more frequently, write throughput decreases while average and peak file sizes decrease.

Compacting every 2,000 writes seems like a good sweet spot before hitting diminishing returns on file size while throughput plummets.

## Testing
Most modules contain unit tests, typically present in a `tests.rs` file.

Integration tests are stored in the `/tests` directory in the project root.

Run all tests:
```sh
cargo test
```
