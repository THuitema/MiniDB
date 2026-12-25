# mini-db

A Rust project for a small database as I study Designing Data-Intensive Applications.

The storage engine in `src/storage/` supports `get`, `put` and `delete`.

## Starting database replicas

Start the leader:

```sh
cargo run -- leader --db [FILE PATH] --addr [IP:PORT]
```

Once the leader is listening, start follower(s):

```sh
cargo run -- follower --db [FILE PATH] --leader-addr [IP:PORT]
```

Use a separate `--db` file for each process. Each follower's `--leader-addr` must match the leader's `--addr`.

## Append-only log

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
