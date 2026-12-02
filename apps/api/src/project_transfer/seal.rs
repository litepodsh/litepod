//! Passphrase sealing for exported secrets: Argon2id derives a key from the
//! passphrase and a per-file salt, then the same AES-256-GCM helpers the rest of
//! the app uses seal each value. The instance's own `ENCRYPTION_KEY` never leaves.

use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use rand::Rng;

use crate::dtos::response::AppError;
use crate::utils::security::{decrypt_data, encrypt_data};

const CHECK: &str = "litepod-project-export";
const MIN_PASSPHRASE: usize = 12;

pub struct Sealer {
    key: [u8; 32],
}

impl Sealer {
    /// New key for an export; returns the sealer plus the salt and check to store.
    pub fn create(passphrase: &str) -> Result<(Self, String, String), AppError> {
        if passphrase.chars().count() < MIN_PASSPHRASE {
            return Err(AppError::ValidationError(format!(
                "The passphrase must have at least {MIN_PASSPHRASE} characters"
            )));
        }
        let mut salt = [0u8; 16];
        rand::rng().fill_bytes(&mut salt);
        let sealer = Self::derive(passphrase, &salt)?;
        let check = sealer.seal(CHECK)?;
        Ok((sealer, BASE64.encode(salt), check))
    }

    /// Key for an import; fails when the passphrase does not open `check`.
    pub fn open(passphrase: &str, salt: &str, check: &str) -> Result<Self, AppError> {
        let salt = BASE64
            .decode(salt)
            .map_err(|_| AppError::ValidationError("The file's secret salt is damaged".into()))?;
        let sealer = Self::derive(passphrase, &salt)?;
        match sealer.unseal(check) {
            Ok(value) if value == CHECK => Ok(sealer),
            _ => Err(AppError::ValidationError(
                "That passphrase does not open this file".into(),
            )),
        }
    }

    fn derive(passphrase: &str, salt: &[u8]) -> Result<Self, AppError> {
        let raw = argon2::hash_raw(
            passphrase.as_bytes(),
            salt,
            &argon2::Config::rfc9106_low_mem(),
        )
        .map_err(|error| AppError::InternalError(format!("key derivation: {error}")))?;
        let key: [u8; 32] = raw
            .try_into()
            .map_err(|_| AppError::InternalError("key derivation: wrong length".into()))?;
        Ok(Self { key })
    }

    pub fn seal(&self, value: &str) -> Result<String, AppError> {
        encrypt_data(value, &self.key).map_err(AppError::InternalError)
    }

    pub fn unseal(&self, value: &str) -> Result<String, AppError> {
        decrypt_data(value, &self.key)
            .map_err(|_| AppError::ValidationError("A secret in the file is damaged".into()))
    }
}
