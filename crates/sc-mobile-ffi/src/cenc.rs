use sc_cenc::CencSession;

use crate::error::MobileError;

#[derive(uniffi::Object)]
pub struct MobileCencSession {
    inner: CencSession,
}

#[uniffi::export]
impl MobileCencSession {
    #[uniffi::constructor]
    pub fn from_init(init_bytes: Vec<u8>, key: Vec<u8>) -> Result<Self, MobileError> {
        let key_arr: [u8; 16] = key.try_into().map_err(|_| MobileError::InvalidArg {
            reason: "CENC key must be 16 bytes".into(),
        })?;
        let inner =
            CencSession::from_init(&init_bytes, key_arr).map_err(|err| MobileError::Crypto {
                reason: err.to_string(),
            })?;
        Ok(Self { inner })
    }

    pub fn clear_init(&self) -> Vec<u8> {
        self.inner.clear_init().to_vec()
    }

    pub fn is_encrypted(&self) -> bool {
        self.inner.is_encrypted()
    }

    pub fn decrypt_segment(&self, segment: Vec<u8>) -> Result<Vec<u8>, MobileError> {
        self.inner
            .decrypt_segment(&segment)
            .map_err(|err| MobileError::Crypto {
                reason: err.to_string(),
            })
    }
}

#[uniffi::export]
pub fn decrypt_hls_aes128(
    data: Vec<u8>,
    key: Vec<u8>,
    iv: Vec<u8>,
) -> Result<Vec<u8>, MobileError> {
    let key_arr: [u8; 16] = key.try_into().map_err(|_| MobileError::InvalidArg {
        reason: "AES-128 key must be 16 bytes".into(),
    })?;
    let iv_arr: [u8; 16] = iv.try_into().map_err(|_| MobileError::InvalidArg {
        reason: "AES-128 IV must be 16 bytes".into(),
    })?;
    sc_cenc::decrypt_hls_aes128(&data, &key_arr, &iv_arr).map_err(|err| MobileError::Crypto {
        reason: err.to_string(),
    })
}
