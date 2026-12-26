use std::io;

pub struct Record {
    pub timestamp: u64,
    pub key: Vec<u8>,
    pub value: Vec<u8>,
    pub tombstone: bool,
}

// [crc32 (4) | timestamp (8) | key_len (4) | val_len (4) | tombstone (1) | key | value]
pub const HEADER_LEN: usize = 4 + 8 + 4 + 4 + 1;

impl Record {
    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(HEADER_LEN + self.key.len() + self.value.len());
        buf.extend_from_slice(&[0u8; 4]); // crc placeholder
        buf.extend_from_slice(&self.timestamp.to_le_bytes());
        buf.extend_from_slice(&(self.key.len() as u32).to_le_bytes());
        buf.extend_from_slice(&(self.value.len() as u32).to_le_bytes());
        buf.push(if self.tombstone { 1 } else { 0 });
        buf.extend_from_slice(&self.key);
        buf.extend_from_slice(&self.value);

        let crc = crc32fast::hash(&buf[4..]);
        buf[0..4].copy_from_slice(&crc.to_le_bytes());
        buf
    }

    pub fn decode(buf: &[u8]) -> io::Result<(Self, usize)> {
        if buf.len() < HEADER_LEN {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short header"));
        }
        let stored_crc = u32::from_le_bytes(buf[0..4].try_into().unwrap());
        let timestamp = u64::from_le_bytes(buf[4..12].try_into().unwrap());
        let key_len = u32::from_le_bytes(buf[12..16].try_into().unwrap()) as usize;
        let val_len = u32::from_le_bytes(buf[16..20].try_into().unwrap()) as usize;
        let tombstone = buf[20] == 1;
        let total = HEADER_LEN + key_len + val_len;
        if buf.len() < total {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short body"));
        }
        let actual_crc = crc32fast::hash(&buf[4..total]);
        if actual_crc != stored_crc {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "crc mismatch"));
        }
        Ok((
            Record {
                timestamp,
                key: buf[HEADER_LEN..HEADER_LEN + key_len].to_vec(),
                value: buf[HEADER_LEN + key_len..total].to_vec(),
                tombstone,
            },
            total,
        ))
    }
}
