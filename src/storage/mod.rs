use record::{HEADER_LEN, MAX_BYTES, Record};
use std::fs::OpenOptions;
use std::io::{self, BufReader, ErrorKind, Seek};
use std::os::unix::fs::FileExt;
use std::{
    collections::HashMap,
    fs::File,
    path::{Path, PathBuf},
};

mod compaction;
mod log;
mod record;

#[cfg(test)]
mod tests;

pub struct Storage {
    // index maps key to (record offset, record length)
    index: HashMap<Vec<u8>, (u64, usize)>,
    file: File,
    path: PathBuf,
}

impl Storage {
    // Creates a new storage file if no file exists at the path, 
    // otherwise opens the existing file and builds an index
    pub fn open_or_create(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref();

        match Self::create(path) {
            Ok(storage) => Ok(storage),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Self::open(path),
            Err(e) => Err(e)
        }
    }

    // Creates new data file
    pub fn create(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref();
        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .create_new(true)
            .open(path)?;

        // Sync file to disk and parent directory
        file.sync_all()?;

        let parent_dir = path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        File::open(parent_dir)?.sync_all()?;

        Ok(Self {
            index: HashMap::new(),
            file,
            path: path.to_path_buf(),
        })
    }

    // Reopens existing data file and attempts to rebuild index
    // If any record fails to parse or has an invalid checksum, the whole operation fails
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref();
        let mut file = OpenOptions::new()
            .read(true)
            .append(true)
            .open(path)?;

        file.seek(std::io::SeekFrom::Start(0))?;

        // scan file to build index
        let mut index: HashMap<Vec<u8>, (u64, usize)> = HashMap::new();

        // default buffer size of 8 KiB
        let mut reader = BufReader::new(&mut file);

        loop {
            match Self::read_next_record(&mut reader) {
                Ok(Some((Record::Put { key, .. }, offset, len))) => {
                    index.insert(key, (offset, len));
                }
                Ok(Some((Record::Delete { key }, _, _))) => {
                    index.remove(&key);
                }
                Ok(None) => break,
                Err(e) => return Err(e),
            }
        }

        Ok(Self {
            index,
            file,
            path: path.to_path_buf(),
        })
    }

    // Returns the value associated with key
    // If the key-value pair doesn't exist, this will return Ok(None)
    pub fn get(&self, key: impl AsRef<[u8]>) -> io::Result<Option<Vec<u8>>> {
        let key = key.as_ref();

        match self.index.get(key).copied() {
            Some((record_offset, record_len)) => {
                let mut buffer = vec![0u8; record_len];
                self.file.read_exact_at(&mut buffer, record_offset)?;
                let record = Self::decode_record(&buffer)?;
                match record {
                    Record::Put {
                        key: record_key,
                        value,
                    } if record_key == key => Ok(Some(value)),
                    _ => Err(io::Error::new(
                        ErrorKind::InvalidData,
                        "index points to the wrong record",
                    )),
                }
            }
            None => Ok(None),
        }
    }

    // Inserts key and value into the database and hash index,
    // overwriting an existing value if the key has already been written
    // Key and value must not exceed MAX_BYTES bytes
    pub fn put(&mut self, key: impl Into<Vec<u8>>, value: impl AsRef<[u8]>) -> io::Result<()> {
        let key = key.into();
        if key.len() > MAX_BYTES {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "key size exceeds limit",
            ));
        }

        let value = value.as_ref();
        if value.len() > MAX_BYTES {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "value size exceeds limit",
            ));
        }

        // write put record
        let record = Record::Put {
            key: key.clone(),
            value: value.to_vec(),
        };

        let location = Self::append_record(&mut self.file, record)?;

        // update index after successfully writing the record
        self.index.insert(key, location);

        Ok(())
    }

    // "Removes" the key-value pair by appending a delete record to the log
    // and removing the entry from the hash index
    // If the entry exists, returns the value
    pub fn delete(&mut self, key: impl AsRef<[u8]>) -> io::Result<Option<Vec<u8>>> {
        let key = key.as_ref();

        match self.index.get(key).copied() {
            Some((record_offset, record_len)) => {
                let mut buffer = vec![0u8; record_len];
                self.file.read_exact_at(&mut buffer, record_offset)?;
                let record = Self::decode_record(&buffer)?;
                let value = match record {
                    Record::Put {
                        key: record_key,
                        value,
                    } if record_key == key => value,
                    _ => {
                        return Err(io::Error::new(
                            ErrorKind::InvalidData,
                            "index points to the wrong record",
                        ));
                    }
                };

                // write delete record
                let delete_record = Record::Delete { key: key.to_vec() };
                Self::append_record(&mut self.file, delete_record)?;

                // remove from index
                self.index.remove(key);

                Ok(Some(value))
            }
            None => Ok(None),
        }
    }
}
