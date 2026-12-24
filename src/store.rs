use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, Write};

use crate::record::Record;

pub type Result<T> = io::Result<T>;

pub struct KvStore {
    file: File,
    index: HashMap<Vec<u8>, u64>, // key -> byte offset of latest record
}

impl KvStore {
    pub fn open(path: &str) -> Result<Self> {
        let mut file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(path)?;

        let mut index = HashMap::new();
        let mut buf = Vec::new();
        file.seek(io::SeekFrom::Start(0))?;
        file.read_to_end(&mut buf)?;

        let mut pos = 0usize;
        while pos < buf.len() {
            let (rec, n) = Record::decode(&buf[pos..])?;
            if rec.tombstone {
                index.remove(&rec.key);
            } else {
                index.insert(rec.key.clone(), pos as u64);
            }
            pos += n;
        }

        Ok(Self { file, index })
    }

    pub fn set(&mut self, key: &[u8], value: &[u8]) -> Result<()> {
        let rec = Record {
            key: key.to_vec(),
            value: value.to_vec(),
            tombstone: false,
        };
        let offset = self.file.seek(io::SeekFrom::End(0))?;
        self.file.write_all(&rec.encode())?;
        self.file.sync_all()?;
        self.index.insert(key.to_vec(), offset);
        Ok(())
    }

    pub fn delete(&mut self, key: &[u8]) -> Result<()> {
        let rec = Record {
            key: key.to_vec(),
            value: vec![],
            tombstone: true,
        };
        self.file.seek(io::SeekFrom::End(0))?;
        self.file.write_all(&rec.encode())?;
        self.file.sync_all()?;
        self.index.remove(key);
        Ok(())
    }

    pub fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        let Some(&offset) = self.index.get(key) else {
            return Ok(None);
        };

        self.file.seek(io::SeekFrom::Start(offset))?;
        let mut header = [0u8; 9];
        self.file.read_exact(&mut header)?;
        let key_len = u32::from_le_bytes(header[0..4].try_into().unwrap()) as usize;
        let val_len = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;

        let mut body = vec![0u8; key_len + val_len];
        self.file.read_exact(&mut body)?;

        let mut rec_buf = Vec::with_capacity(9 + body.len());
        rec_buf.extend_from_slice(&header);
        rec_buf.extend_from_slice(&body);
        let (rec, _) = Record::decode(&rec_buf)?;
        if rec.tombstone {
            return Ok(None);
        }
        Ok(Some(rec.value))
    }
}
