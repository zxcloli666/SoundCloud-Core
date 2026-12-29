use crate::error::Result;
use crate::init::{TrackEncryption, rewrite_init_segment};
use crate::segment::decrypt_moof_segments;

#[derive(Debug, Clone)]
pub struct CencSession {
    key: [u8; 16],
    clear_init: Vec<u8>,
    encryption: Option<TrackEncryption>,
}

impl CencSession {
    pub fn from_init(init_bytes: &[u8], key: [u8; 16]) -> Result<Self> {
        let (clear_init, encryption) = rewrite_init_segment(init_bytes)?;
        Ok(Self {
            key,
            clear_init,
            encryption,
        })
    }

    pub fn clear_init(&self) -> &[u8] {
        &self.clear_init
    }

    pub fn encryption(&self) -> Option<&TrackEncryption> {
        self.encryption.as_ref()
    }

    pub fn is_encrypted(&self) -> bool {
        self.encryption.as_ref().is_some_and(|e| e.is_protected)
    }

    pub fn decrypt_segment(&self, m4s: &[u8]) -> Result<Vec<u8>> {
        let Some(enc) = self.encryption.as_ref().filter(|e| e.is_protected) else {
            return Ok(m4s.to_vec());
        };
        let mut out = m4s.to_vec();
        decrypt_moof_segments(&mut out, &self.key, Some(enc))?;
        Ok(out)
    }
}
