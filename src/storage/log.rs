use super::{HEADER_LEN, Record, Storage};
use std::{
    fs::File,
    io::{self, ErrorKind, Read, Seek, Write},
};

impl Storage {
    // Writes the record to the end of file, returning the offset of the first byte
    pub(super) fn append_record(file: &mut File, record: &Record) -> io::Result<u64> {
        let record_offset = file.seek(std::io::SeekFrom::End(0))?;
        let buffer = Self::encode_record(record);

        // WARNING: a failed partial-write may still leave part of the record in the file
        file.write_all(&buffer)?;
        file.sync_data()?;

        Ok(record_offset)
    }

    // Returns next record parsed into Record, and byte offset in file of record start
    // If EOF, None is returned
    pub(super) fn read_next_record<R: Read + Seek>(
        reader: &mut R,
    ) -> io::Result<Option<(Record, u64)>> {
        let record_offset = reader.stream_position()?;

        // Parse header to get key and value lengths
        let mut bytes = vec![0u8; HEADER_LEN];
        match reader.read_exact(&mut bytes[..1]) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        }
        reader.read_exact(&mut bytes[1..])?;

        let (_, _, key_len, value_len) = Self::decode_header(&bytes)?;

        // Read key and value
        let mut payload = vec![0u8; key_len + value_len];
        reader.read_exact(&mut payload)?;
        bytes.extend_from_slice(&payload);

        let record = Self::decode_record(&bytes)?;
        Ok(Some((record, record_offset)))
    }
}
