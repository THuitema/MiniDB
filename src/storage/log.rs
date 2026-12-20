use super::{HEADER_LEN, Record, Storage};
use std::{
    fs::File,
    io::{self, ErrorKind, Read, Seek, Write},
};

impl Storage {
    // Writes the record to the end of file, returning its offset and encoded length
    pub(super) fn append_record(file: &mut File, record: &Record) -> io::Result<(u64, usize)> {
        let record_offset = file.seek(std::io::SeekFrom::End(0))?;
        let buffer = Self::encode_record(record);

        // WARNING: a failed partial-write may still leave part of the record in the file
        file.write_all(&buffer)?;
        file.sync_data()?;

        Ok((record_offset, buffer.len()))
    }

    // Returns the next record, its byte offset and its encoded length
    // If EOF, None is returned
    pub(super) fn read_next_record<R: Read + Seek>(
        reader: &mut R,
    ) -> io::Result<Option<(Record, u64, usize)>> {
        let record_offset = reader.stream_position()?;

        // Parse header to get the protobuf payload length
        let mut bytes = vec![0u8; HEADER_LEN];
        match reader.read_exact(&mut bytes[..1]) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        }
        reader.read_exact(&mut bytes[1..])?;

        let (_, payload_len) = Self::decode_header(&bytes)?;
        bytes.resize(HEADER_LEN + payload_len, 0);
        reader.read_exact(&mut bytes[HEADER_LEN..])?;

        let record = Self::decode_record(&bytes)?;
        Ok(Some((record, record_offset, bytes.len())))
    }
}
