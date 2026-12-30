use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::record::Record;

pub type Result<T> = io::Result<T>;

const MAX_SEGMENT_BYTES: u64 = 1024 * 1024;

pub struct KvStore {
    dir: PathBuf,
    active_id: u64,
    file: File,
    index: HashMap<Vec<u8>, (u64, u64)>, // key -> (file_id, offset)
}

impl KvStore {
    pub fn open(path: &str) -> Result<Self> {
        let dir = PathBuf::from(path);
        fs::create_dir_all(&dir)?;

        let mut ids = segment_ids(&dir)?;
        if ids.is_empty() {
            ids.push(1);
            File::create(segment_path(&dir, 1))?;
        }

        let mut index = HashMap::new();
        for &id in &ids {
            let mut f = OpenOptions::new()
                .read(true)
                .write(true)
                .open(segment_path(&dir, id))?;
            replay_segment(&mut f, id, &mut index)?;
        }

        let active_id = *ids.last().unwrap();
        let file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(segment_path(&dir, active_id))?;

        Ok(Self {
            dir,
            active_id,
            file,
            index,
        })
    }

    pub fn set(&mut self, key: &[u8], value: &[u8]) -> Result<()> {
        let rec = Record {
            timestamp: now_ms(),
            key: key.to_vec(),
            value: value.to_vec(),
            tombstone: false,
        };
        let offset = self.file.seek(io::SeekFrom::End(0))?;
        self.file.write_all(&rec.encode())?;
        self.file.sync_all()?;
        self.index.insert(key.to_vec(), (self.active_id, offset));
        self.maybe_rotate()?;
        Ok(())
    }

    pub fn delete(&mut self, key: &[u8]) -> Result<()> {
        let rec = Record {
            timestamp: now_ms(),
            key: key.to_vec(),
            value: vec![],
            tombstone: true,
        };
        self.file.seek(io::SeekFrom::End(0))?;
        self.file.write_all(&rec.encode())?;
        self.file.sync_all()?;
        self.index.remove(key);
        self.maybe_rotate()?;
        Ok(())
    }

    fn maybe_rotate(&mut self) -> Result<()> {
        if self.file.metadata()?.len() > MAX_SEGMENT_BYTES {
            self.active_id += 1;
            self.file = OpenOptions::new()
                .read(true)
                .append(true)
                .create(true)
                .open(segment_path(&self.dir, self.active_id))?;
        }
        Ok(())
    }

    pub fn get(&mut self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        let Some(&(file_id, offset)) = self.index.get(key) else {
            return Ok(None);
        };

        let mut buf = Vec::new();
        if file_id == self.active_id {
            self.file.seek(io::SeekFrom::Start(offset))?;
            read_record_into(&mut self.file, &mut buf)?;
        } else {
            let mut f = OpenOptions::new()
                .read(true)
                .open(segment_path(&self.dir, file_id))?;
            f.seek(io::SeekFrom::Start(offset))?;
            read_record_into(&mut f, &mut buf)?;
        }

        let (rec, _) = Record::decode(&buf)?;
        if rec.tombstone {
            return Ok(None);
        }
        Ok(Some(rec.value))
    }

    pub fn compact(&mut self) -> Result<()> {
        let tmp_id = self.active_id + 1;
        let tmp = segment_path(&self.dir, tmp_id);
        let mut tmp_file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&tmp)?;

        let mut new_index = HashMap::new();
        let mut pos = 0u64;

        for (key, &(file_id, offset)) in &self.index {
            let mut buf = Vec::new();
            if file_id == self.active_id {
                self.file.seek(io::SeekFrom::Start(offset))?;
                read_record_into(&mut self.file, &mut buf)?;
            } else {
                let mut f = OpenOptions::new()
                    .read(true)
                    .open(segment_path(&self.dir, file_id))?;
                f.seek(io::SeekFrom::Start(offset))?;
                read_record_into(&mut f, &mut buf)?;
            }
            let (rec, _) = Record::decode(&buf)?;

            let new_rec = Record {
                timestamp: now_ms(),
                key: key.clone(),
                value: rec.value,
                tombstone: false,
            };
            let bytes = new_rec.encode();
            tmp_file.write_all(&bytes)?;
            new_index.insert(key.clone(), (tmp_id, pos));
            pos += bytes.len() as u64;
        }

        tmp_file.sync_all()?;
        drop(tmp_file);

        // remove old segments
        for id in segment_ids(&self.dir)? {
            if id != tmp_id {
                fs::remove_file(segment_path(&self.dir, id))?;
            }
        }

        self.file = OpenOptions::new()
            .read(true)
            .append(true)
            .create(true)
            .open(&tmp)?;
        self.active_id = tmp_id;
        self.index = new_index;
        Ok(())
    }
}

/// Reads exactly one record from `file` into `buf`.
fn read_record_into(file: &mut File, buf: &mut Vec<u8>) -> Result<()> {
    let mut header = [0u8; crate::record::HEADER_LEN];
    file.read_exact(&mut header)?;

    let key_len = u32::from_le_bytes(header[12..16].try_into().unwrap()) as usize;
    let val_len = u32::from_le_bytes(header[16..20].try_into().unwrap()) as usize;
    let body_len = key_len + val_len;

    buf.clear();
    buf.reserve(crate::record::HEADER_LEN + body_len);
    buf.extend_from_slice(&header);

    let mut body = vec![0u8; body_len];
    file.read_exact(&mut body)?;
    buf.extend_from_slice(&body);

    Ok(())
}

/// Replays a segment file into `index`; truncates an incomplete tail.
fn replay_segment(
    file: &mut File,
    file_id: u64,
    index: &mut HashMap<Vec<u8>, (u64, u64)>,
) -> Result<()> {
    let mut buf = Vec::new();
    file.seek(io::SeekFrom::Start(0))?;
    file.read_to_end(&mut buf)?;

    let mut pos = 0usize;
    while pos < buf.len() {
        match Record::decode(&buf[pos..]) {
            Ok((rec, n)) => {
                if rec.tombstone {
                    index.remove(&rec.key);
                } else {
                    index.insert(rec.key.clone(), (file_id, pos as u64));
                }
                pos += n;
            }
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => {
                // crash-mid-write left an incomplete tail; drop it
                file.set_len(pos as u64)?;
                file.sync_all()?;
                break;
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Returns sorted segment IDs found in `dir`.
fn segment_ids(dir: &Path) -> Result<Vec<u64>> {
    let mut ids = Vec::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if let Some(id) = name
            .strip_prefix("seg_")
            .and_then(|s| s.strip_suffix(".db"))
            && let Ok(id) = id.parse::<u64>()
        {
            ids.push(id);
        }
    }
    ids.sort();
    Ok(ids)
}

/// Path for a segment file.
fn segment_path(dir: &Path, id: u64) -> PathBuf {
    dir.join(format!("seg_{id:06}.db"))
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
