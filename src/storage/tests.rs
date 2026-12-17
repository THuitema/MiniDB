use super::{Record, Storage};
use std::{
    io::{self, Cursor, Write},
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

static NEXT_TEST_ID: AtomicU64 = AtomicU64::new(0);

struct TestLog {
    path: PathBuf,
}

impl TestLog {
    fn new() -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let id = NEXT_TEST_ID.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "mini-db-{}-{timestamp}-{id}.log",
            std::process::id()
        ));
        Self { path }
    }
}

impl Drop for TestLog {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

#[test]
fn encode_put_record() {
    let record = Record::Put {
        key: b"key".to_vec(),
        value: b"value".to_vec(),
    };
    let bytes = Storage::encode_record(&record);

    assert_eq!(&bytes[4..], b"\x00\x03\x00\x00\x00\x05\x00\x00\x00keyvalue");
    assert_eq!(&bytes[..4], &crc32fast::hash(&bytes[4..]).to_le_bytes());
}

#[test]
fn encode_delete_record() {
    let record = Record::Delete {
        key: b"key".to_vec(),
    };
    let bytes = Storage::encode_record(&record);

    assert_eq!(&bytes[4..], b"\x01\x03\x00\x00\x00\x00\x00\x00\x00key");
    assert_eq!(&bytes[..4], &crc32fast::hash(&bytes[4..]).to_le_bytes());
}

#[test]
fn decode_record_rejects_bad_header_and_short_payload() {
    let record = Record::Delete {
        key: b"key".to_vec(),
    };
    let bytes = Storage::encode_record(&record);

    assert_eq!(
        Storage::decode_record(&bytes[..12]).err().unwrap().kind(),
        io::ErrorKind::UnexpectedEof
    );
    assert_eq!(
        Storage::decode_record(&bytes[..bytes.len() - 1])
            .err()
            .unwrap()
            .kind(),
        io::ErrorKind::UnexpectedEof
    );

    let mut invalid_op = bytes.clone();
    invalid_op[4] = 2;
    assert_eq!(
        Storage::decode_record(&invalid_op).err().unwrap().kind(),
        io::ErrorKind::InvalidData
    );

    let mut invalid_len = bytes;
    invalid_len[5..9].copy_from_slice(&4097u32.to_le_bytes());
    assert_eq!(
        Storage::decode_record(&invalid_len).err().unwrap().kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn decode_encode_roundtrip() -> io::Result<()> {
    let records = [
        Record::Put {
            key: b"key".to_vec(),
            value: b"value".to_vec(),
        },
        Record::Put {
            key: b"empty".to_vec(),
            value: Vec::new(),
        },
        Record::Delete {
            key: b"key".to_vec(),
        },
    ];

    for record in records {
        let bytes = Storage::encode_record(&record);
        let decoded = Storage::decode_record(&bytes)?;
        match (record, decoded) {
            (
                Record::Put { key, value },
                Record::Put {
                    key: decoded_key,
                    value: decoded_value,
                },
            ) => {
                assert_eq!(decoded_key, key);
                assert_eq!(decoded_value, value);
            }
            (Record::Delete { key }, Record::Delete { key: decoded_key }) => {
                assert_eq!(decoded_key, key);
            }
            _ => panic!("decoded record has the wrong operation"),
        }
    }

    Ok(())
}

#[test]
fn read_next_record_decodes_records_and_tracks_offsets() -> io::Result<()> {
    let put = Storage::encode_record(&Record::Put {
        key: b"key".to_vec(),
        value: b"value".to_vec(),
    });
    let delete = Storage::encode_record(&Record::Delete {
        key: b"key".to_vec(),
    });
    let mut reader = Cursor::new([put.clone(), delete].concat());

    let (record, offset) = Storage::read_next_record(&mut reader)?.unwrap();
    assert_eq!(offset, 0);
    match record {
        Record::Put { key, value } => {
            assert_eq!(key, b"key");
            assert_eq!(value, b"value");
        }
        _ => panic!("expected Put record"),
    }

    let (record, offset) = Storage::read_next_record(&mut reader)?.unwrap();
    assert_eq!(offset, put.len() as u64);
    match record {
        Record::Delete { key } => assert_eq!(key, b"key"),
        _ => panic!("expected Delete record"),
    }
    assert!(Storage::read_next_record(&mut reader)?.is_none());
    Ok(())
}

#[test]
fn read_next_record_rejects_partial_records_and_bad_checksum() {
    let bytes = Storage::encode_record(&Record::Put {
        key: b"key".to_vec(),
        value: b"value".to_vec(),
    });

    let mut partial_header = Cursor::new(bytes[..1].to_vec());
    assert_eq!(
        Storage::read_next_record(&mut partial_header)
            .err()
            .unwrap()
            .kind(),
        io::ErrorKind::UnexpectedEof
    );

    let mut partial_payload = Cursor::new(bytes[..bytes.len() - 1].to_vec());
    assert_eq!(
        Storage::read_next_record(&mut partial_payload)
            .err()
            .unwrap()
            .kind(),
        io::ErrorKind::UnexpectedEof
    );

    let mut damaged = bytes;
    let last_byte = damaged.len() - 1;
    damaged[last_byte] ^= 1;
    let mut bad_checksum = Cursor::new(damaged);
    assert_eq!(
        Storage::read_next_record(&mut bad_checksum)
            .err()
            .unwrap()
            .kind(),
        io::ErrorKind::InvalidData
    );
}

#[test]
fn missing_key_returns_none() -> io::Result<()> {
    let log = TestLog::new();
    let db = Storage::create(&log.path)?;

    assert_eq!(db.get(b"missing")?, None);
    Ok(())
}

#[test]
fn put_then_get_key() -> io::Result<()> {
    let log = TestLog::new();
    let mut db = Storage::create(&log.path)?;

    db.put(b"name".to_vec(), b"Bob")?;

    assert_eq!(db.get(b"name")?, Some(b"Bob".to_vec()));
    Ok(())
}

#[test]
fn get_and_delete_reject_an_index_entry_for_another_key() -> io::Result<()> {
    let log = TestLog::new();
    let mut db = Storage::create(&log.path)?;
    db.put(b"first", b"one")?;
    db.put(b"second", b"two")?;

    let second_location = db.index.get(b"second".as_slice()).copied().unwrap();
    db.index.insert(b"first".to_vec(), second_location);

    assert_eq!(
        db.get(b"first").err().unwrap().kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(
        db.delete(b"first").err().unwrap().kind(),
        io::ErrorKind::InvalidData
    );
    assert_eq!(db.get(b"second")?, Some(b"two".to_vec()));
    Ok(())
}

#[test]
fn get_overwritten_value() -> io::Result<()> {
    let log = TestLog::new();
    let mut db = Storage::create(&log.path)?;

    db.put(b"name".to_vec(), b"Bob")?;
    db.put(b"name".to_vec(), b"Tom")?;

    assert_eq!(db.get(b"name")?, Some(b"Tom".to_vec()));
    drop(db);
    Ok(())
}

#[test]
fn overwrite_survives_reopening() -> io::Result<()> {
    let log = TestLog::new();
    let mut db = Storage::create(&log.path)?;
    db.put(b"name", b"Bob")?;
    db.put(b"name", b"Tom")?;

    assert_eq!(db.get(b"name")?, Some(b"Tom".to_vec()));
    drop(db);

    let db = Storage::open(&log.path)?;
    assert_eq!(db.get(b"name")?, Some(b"Tom".to_vec()));
    Ok(())
}

#[test]
fn delete_key_returns_none() -> io::Result<()> {
    let log = TestLog::new();
    let mut db = Storage::create(&log.path)?;

    db.put(b"name", b"Bob")?;
    db.delete(b"name")?;

    assert_eq!(db.get(b"name")?, None);
    drop(db);
    Ok(())
}

#[test]
fn delete_survives_reopening() -> io::Result<()> {
    let log = TestLog::new();
    let mut db = Storage::create(&log.path)?;
    db.put(b"name", b"Bob")?;
    db.delete(b"name")?;

    assert_eq!(db.get(b"name")?, None);
    drop(db);

    let db = Storage::open(&log.path)?;
    assert_eq!(db.get(b"name")?, None);
    Ok(())
}

#[test]
fn complex_reopen() -> io::Result<()> {
    let log = TestLog::new();
    let mut db = Storage::create(&log.path)?;
    db.put(b"name", b"Bob")?;
    db.put(b"age", b"21")?;
    db.put(b"role", b"Engineer")?;
    db.delete(b"age")?;
    db.put(b"name", "Tom")?;

    drop(db);

    let db = Storage::open(&log.path)?;
    assert_eq!(db.get(b"name")?, Some(b"Tom".to_vec()));
    assert_eq!(db.get(b"age")?, None);
    assert_eq!(db.get(b"role")?, Some(b"Engineer".to_vec()));
    Ok(())
}

#[test]
fn compact_keeps_only_latest_live_records() -> io::Result<()> {
    let log = TestLog::new();
    let mut db = Storage::create(&log.path)?;
    db.put(b"name", b"Bob")?;
    db.put(b"age", b"21")?;
    db.put(b"role", b"Engineer")?;
    db.delete(b"age")?;
    db.put(b"name", b"Tom")?;

    let size_before = std::fs::metadata(&log.path)?.len();
    db.compact()?;

    // Only two put records should remain: name=Tom (20 bytes) and role=Engineer (25 bytes)
    assert!(std::fs::metadata(&log.path)?.len() < size_before);
    assert_eq!(std::fs::metadata(&log.path)?.len(), 45);
    assert_eq!(db.get(b"name")?, Some(b"Tom".to_vec()));
    assert_eq!(db.get(b"age")?, None);
    assert_eq!(db.get(b"role")?, Some(b"Engineer".to_vec()));

    drop(db);
    Ok(())
}

#[test]
fn reopen_and_write_after_compact() -> io::Result<()> {
    let log = TestLog::new();
    let mut db = Storage::create(&log.path)?;
    db.put(b"name", b"Bob")?;
    db.put(b"age", b"21")?;
    db.put(b"role", b"Engineer")?;
    db.delete(b"age")?;
    db.put(b"name", b"Tom")?;

    db.compact()?;

    // Only two put records should remain: name=Tom (20 bytes) and role=Engineer (25 bytes)
    db.put(b"name", b"John")?;
    db.put(b"role", b"Architect")?;

    drop(db);
    let db = Storage::open(&log.path)?;
    assert_eq!(db.get(b"name")?, Some(b"John".to_vec()));
    assert_eq!(db.get(b"age")?, None);
    assert_eq!(db.get(b"role")?, Some(b"Architect".to_vec()));
    Ok(())
}

#[test]
fn open_rejects_partial_record() -> io::Result<()> {
    let log = TestLog::new();
    let mut db = Storage::create(&log.path)?;
    db.put(b"name", b"Bob")?;
    drop(db);

    // The record declares a 5-byte value, but the last 3 bytes are missing
    let mut file = std::fs::OpenOptions::new().append(true).open(&log.path)?;
    let record = Storage::encode_record(&Record::Put {
        key: b"lost".to_vec(),
        value: b"abcde".to_vec(),
    });
    file.write_all(&record[..record.len() - 3])?;
    drop(file);

    let error = match Storage::open(&log.path) {
        Ok(_) => panic!("open accepted a truncated record"),
        Err(error) => error,
    };
    assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    Ok(())
}
