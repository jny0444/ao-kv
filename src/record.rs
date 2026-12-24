use std::io;

pub struct Record {
    // 9 bytes -> 4 for key len, 4 for val len, 1 for bool
    pub key: Vec<u8>,
    pub value: Vec<u8>,
    pub tombstone: bool,
}

impl Record {
    pub fn encode(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(9 + self.key.len() + self.value.len());

        buf.extend_from_slice(&(self.key.len() as u32).to_le_bytes());
        buf.extend_from_slice(&(self.value.len() as u32).to_le_bytes());
        buf.push(if self.tombstone { 1 } else { 0 });
        buf.extend_from_slice(&self.key);
        buf.extend_from_slice(&self.value);

        buf
    }

    pub fn decode(buf: &[u8]) -> io::Result<(Self, usize)> {
        if buf.len() < 9 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short header"));
        }
        let key_len = u32::from_le_bytes(buf[0..4].try_into().unwrap()) as usize;
        let val_len = u32::from_le_bytes(buf[4..8].try_into().unwrap()) as usize;
        let tombstone = buf[8] == 1;
        let total = 9 + key_len + val_len;
        if buf.len() < total {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short body"));
        }
        Ok((
            Record {
                key: buf[9..9 + key_len].to_vec(),
                value: buf[9 + key_len..total].to_vec(),
                tombstone,
            },
            total,
        ))
    }
}
