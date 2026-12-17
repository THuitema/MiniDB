use super::{HEADER_LEN, Record, Storage};
use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    io::{self, BufReader, Seek},
    path::{Path, PathBuf},
};

impl Storage {
    /*
    Replaces the log and hash index by removing all old redundant put records and delete records
    The new log will only contain the most recent key-value entries that haven't been deleted
    The new hash index will contain the same keys as before, but with updated record offsets
    corresponding to the new log
     */
    pub fn compact(&mut self) -> io::Result<()> {
        let mut temp_path = self.path.as_os_str().to_os_string();
        temp_path.push(".tmp");
        let temp_path = PathBuf::from(temp_path);

        let mut compacted_file = match OpenOptions::new()
            .read(true)
            .append(true)
            .create_new(true)
            .open(&temp_path)
        {
            Err(e) => return Err(e),
            Ok(file) => file,
        };

        let mut compacted_index: HashMap<Vec<u8>, (u64, usize)> = HashMap::new();

        // NOTE: sequential scan is generally more efficient than random seeks using the hash index's record offsets

        self.file.seek(std::io::SeekFrom::Start(0))?;
        let mut reader = BufReader::new(&mut self.file);

        loop {
            match Self::read_next_record(&mut reader) {
                Ok(Some((Record::Put { key, value }, record_offset))) => {
                    // if this is the latest update for the key, add to the new log and index
                    if self.index.get(&key)
                        == Some(&(record_offset, HEADER_LEN + key.len() + value.len()))
                    {
                        let new_record = Record::Put {
                            key: key.clone(),
                            value: value.clone(),
                        };
                        let new_record_offset =
                            Self::append_record(&mut compacted_file, &new_record)?;
                        let new_record_len = HEADER_LEN + key.len() + value.len();
                        compacted_index.insert(key, (new_record_offset, new_record_len));
                    }
                }
                Ok(Some((Record::Delete { key: _ }, _))) => continue,
                Ok(None) => break,
                Err(e) => return Err(e),
            }
        }

        compacted_file.sync_all()?; // persist all file contents and metadata to disk

        // Replace original file and index with the compacted ones
        std::fs::rename(&temp_path, &self.path)?;
        self.file = compacted_file;
        self.index = compacted_index;

        // Force filesystem to commit the updated directory entry to disk
        let parent_dir = self
            .path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        File::open(parent_dir)?.sync_all()?;
        Ok(())
    }
}
