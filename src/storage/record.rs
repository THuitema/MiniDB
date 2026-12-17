use super::Storage;
use std::io::{self, ErrorKind};

const CRC32_BYTES: usize = 4;
const OP_BYTES: usize = 1;
const LEN_BYTES: usize = 4;
pub(super) const MAX_BYTES: usize = 4096;
pub(super) const HEADER_LEN: usize = CRC32_BYTES + OP_BYTES + 2 * LEN_BYTES;

/*
Record byte format
Put:    <crc32: u32><op: u8 = 0><key_len: u32><value_len: u32><key bytes><value bytes>
Delete: <crc32: u32><op: u8 = 1><key_len: u32><value_len: u32 = 0><key bytes>
*/
pub(super) enum Record {
    Put { key: Vec<u8>, value: Vec<u8> },
    Delete { key: Vec<u8> },
}

impl Storage {
    // Encodes record into byte format specified at top of file
    pub(super) fn encode_record(record: &Record) -> Vec<u8> {
        let (op, key, value): (u8, &[u8], &[u8]) = match record {
            Record::Put { key, value, .. } => (0, key, value),
            Record::Delete { key } => (1, key, &[]),
        };

        let mut bytes =
            Vec::with_capacity(CRC32_BYTES + OP_BYTES + 2 * LEN_BYTES + key.len() + value.len());
        bytes.extend_from_slice(&[0; CRC32_BYTES]); // compute checksum after putting values in buffer
        bytes.push(op);
        bytes.extend_from_slice(&(key.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&(value.len() as u32).to_le_bytes());
        bytes.extend_from_slice(key);
        bytes.extend_from_slice(value);

        let checksum = crc32fast::hash(&bytes[CRC32_BYTES..]);
        bytes[..CRC32_BYTES].copy_from_slice(&checksum.to_le_bytes());
        bytes
    }

    // Parses bytes for checksum, op, key_len, value_len
    pub(super) fn decode_header(bytes: &[u8]) -> io::Result<(u32, u8, usize, usize)> {
        if bytes.len() < HEADER_LEN {
            return Err(io::Error::new(
                ErrorKind::UnexpectedEof,
                "incomplete record header",
            ));
        }

        let checksum = u32::from_le_bytes(bytes[..CRC32_BYTES].try_into().unwrap());

        let op = bytes[CRC32_BYTES];
        if op != 0 && op != 1 {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "invalid operation code",
            ));
        }

        let key_len_offset = CRC32_BYTES + OP_BYTES;
        let value_len_offset = key_len_offset + LEN_BYTES;
        let key_len =
            Self::decode_len(bytes[key_len_offset..value_len_offset].try_into().unwrap())?;
        let value_len = Self::decode_len(bytes[value_len_offset..HEADER_LEN].try_into().unwrap())?;
        if op == 1 && value_len != 0 {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "delete record has a value",
            ));
        }

        Ok((checksum, op, key_len, value_len))
    }

    // Parses bytes into a Record, while verifying checksum
    pub(super) fn decode_record(bytes: &[u8]) -> io::Result<Record> {
        let (checksum_field, op, key_len, value_len) = Self::decode_header(bytes)?;

        let record_len = HEADER_LEN + key_len + value_len;

        if bytes.len() < record_len {
            return Err(io::Error::new(
                ErrorKind::UnexpectedEof,
                "incomplete record payload",
            ));
        }
        if bytes.len() > record_len {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "extra bytes after record",
            ));
        }

        // Verify checksum
        let actual_checksum = crc32fast::hash(&bytes[CRC32_BYTES..]);
        if checksum_field != actual_checksum {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "invalid CRC32 checksum",
            ));
        }

        // Read key and value
        let value_offset = HEADER_LEN + key_len;
        let mut key: Vec<u8> = Vec::with_capacity(key_len);
        key.extend_from_slice(&bytes[HEADER_LEN..value_offset]);

        if op == 1 {
            return Ok(Record::Delete { key });
        } else {
            let mut value: Vec<u8> = Vec::with_capacity(value_len);
            value.extend_from_slice(&bytes[value_offset..]);
            return Ok(Record::Put { key, value });
        }
    }

    // converts a little-endian u32 to usize, while checking that it is less than the max length constraint
    fn decode_len(bytes: [u8; LEN_BYTES]) -> io::Result<usize> {
        let len = usize::try_from(u32::from_le_bytes(bytes)).map_err(|_| {
            io::Error::new(
                ErrorKind::InvalidData,
                format!("Length size does not fit usize"),
            )
        })?;
        if len > MAX_BYTES {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                format!("Length size exceeds limit"),
            ));
        }
        Ok(len)
    }
}
