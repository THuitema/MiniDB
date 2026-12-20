use super::Storage;
use prost::Message;
use proto::record::Operation;
use std::io::{self, ErrorKind};

mod proto {
    include!(concat!(env!("OUT_DIR"), "/storage.rs"));
}

const CRC32_BYTES: usize = 4;
const LEN_BYTES: usize = 4;
pub(super) const MAX_BYTES: usize = 4096;
pub(super) const HEADER_LEN: usize = CRC32_BYTES + LEN_BYTES;
const MAX_PAYLOAD_BYTES: usize = 2 * MAX_BYTES + 32;

#[cfg_attr(test, derive(Clone, Debug, PartialEq))]
pub(super) enum Record {
    Put { key: Vec<u8>, value: Vec<u8> },
    Delete { key: Vec<u8> },
}

impl From<Record> for proto::Record {
    fn from(record: Record) -> proto::Record {
        let operation = match record {
            Record::Put { key, value } => {
                Operation::Put(proto::Put { key, value })
            }
            Record::Delete { key } => {
                Operation::Delete(proto::Delete { key })
            }
        };

        Self {
            operation: Some(operation),
        }
    }
}

impl TryFrom<proto::Record> for Record {
    type Error = io::Error;

    fn try_from(record: proto::Record) -> io::Result<Self> {
        match record.operation {
            Some(Operation::Put(put)) => {
                if put.key.len() > MAX_BYTES || put.value.len() > MAX_BYTES {
                    return Err(io::Error::new(
                        ErrorKind::InvalidData,
                        "key or value exceeds size limit",
                    ));
                }

                Ok(Record::Put {
                    key: put.key,
                    value: put.value,
                })
            }
            Some(Operation::Delete(delete)) => {
                if delete.key.len() > MAX_BYTES {
                    return Err(io::Error::new(
                        ErrorKind::InvalidData,
                        "key exceeds size limit",
                    ));
                }

                Ok(Record::Delete { key: delete.key })
            }
            None => Err(io::Error::new(
                ErrorKind::InvalidData,
                "record is missing an operation",
            )),
        }
    }
}

impl Storage {
    // Encodes record into byte format specified at top of file
    pub(super) fn encode_record(record: Record) -> Vec<u8> {
        let message = proto::Record::from(record);
        let payload_len = message.encoded_len();

        let mut bytes = Vec::with_capacity(HEADER_LEN + payload_len);

        bytes.extend_from_slice(&[0; CRC32_BYTES]);
        bytes.extend_from_slice(&(payload_len as u32).to_le_bytes());
        message.encode(&mut bytes).unwrap();

        // compute and write checksum
        let checksum = crc32fast::hash(&bytes[CRC32_BYTES..]);
        bytes[..CRC32_BYTES].copy_from_slice(&checksum.to_le_bytes());
        bytes
    }

    // Returns (checksum, payload_len) fields of record header
    pub(super) fn decode_header(bytes: &[u8]) -> io::Result<(u32, usize)> {
        if bytes.len() < HEADER_LEN {
            return Err(io::Error::new(
                ErrorKind::UnexpectedEof,
                "incomplete record header",
            ));
        }

        let checksum = u32::from_le_bytes(bytes[..CRC32_BYTES].try_into().unwrap());

        let payload_len =
            u32::from_le_bytes(bytes[CRC32_BYTES..HEADER_LEN].try_into().unwrap()) as usize;
        if payload_len > MAX_PAYLOAD_BYTES {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                "payload exceeds size limit",
            ));
        }

        Ok((checksum, payload_len))
    }

    // Parses bytes into a Record, while verifying checksum
    pub(super) fn decode_record(bytes: &[u8]) -> io::Result<Record> {
        let (checksum_field, payload_len) = Self::decode_header(bytes)?;

        let record_len = HEADER_LEN + payload_len;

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

        let message = proto::Record::decode(&bytes[HEADER_LEN..])
            .map_err(|e| io::Error::new(ErrorKind::InvalidData, e))?;

        Record::try_from(message)
    }
}
