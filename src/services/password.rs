use argon2::password_hash::{
    rand_core::OsRng, PasswordHash, PasswordHasher as _, PasswordVerifier, SaltString,
};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::Engine;
use rand::distributions::Alphanumeric;
use rand::Rng;

use crate::domain::errors::{err_detail, AppError, AppResult};

/// Known text hashed with the configured pepper so a restored database can
/// prove the supplied pepper is the right one without knowing a password.
pub const PEPPER_VERIFIER_TEXT: &str = "7aseb-pepper-verifier-v1";

const ARGON_MEMORY_KIB: u32 = 19_456;
const ARGON_ITERATIONS: u32 = 2;
const ARGON_PARALLELISM: u32 = 1;

/// Argon2id hasher with an optional pepper loaded from the environment.
#[derive(Clone)]
pub struct PasswordHasher {
    pepper: Option<Vec<u8>>,
}

impl std::fmt::Debug for PasswordHasher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordHasher")
            .field("pepper", &self.pepper.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

impl PasswordHasher {
    pub fn new(pepper: Option<Vec<u8>>) -> Self {
        Self { pepper }
    }

    pub fn pepper_enabled(&self) -> bool {
        self.pepper.is_some()
    }

    fn argon2(&self) -> AppResult<Argon2<'_>> {
        let params = Params::new(
            ARGON_MEMORY_KIB,
            ARGON_ITERATIONS,
            ARGON_PARALLELISM,
            Some(32),
        )
        .map_err(|e| err_detail("error.password_hash", e.to_string()))?;
        match &self.pepper {
            Some(secret) if !secret.is_empty() => {
                Argon2::new_with_secret(secret, Algorithm::Argon2id, Version::V0x13, params)
                    .map_err(|e| err_detail("error.password_hash", e.to_string()))
            }
            _ => Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params)),
        }
    }

    pub fn hash(&self, password: &str) -> AppResult<String> {
        let salt = SaltString::generate(&mut OsRng);
        let hash = self
            .argon2()?
            .hash_password(password.as_bytes(), &salt)
            .map_err(AppError::from)?;
        Ok(hash.to_string())
    }

    pub fn verify(&self, password: &str, phc: &str) -> bool {
        let Ok(parsed) = PasswordHash::new(phc) else {
            return false;
        };
        let Ok(argon2) = self.argon2() else {
            return false;
        };
        argon2.verify_password(password.as_bytes(), &parsed).is_ok()
    }
}

pub fn decode_pepper(value: &str) -> AppResult<Option<Vec<u8>>> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(trimmed)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(trimmed))
        .map_err(|e| err_detail("error.pepper_invalid", e.to_string()))?;
    if decoded.len() < 16 {
        return Err(AppError::new("error.pepper_invalid"));
    }
    Ok(Some(decoded))
}

/// Generate a 12+ character temporary password.
pub fn temporary_password() -> String {
    let mut rng = rand::thread_rng();
    loop {
        let candidate: String = (0..14).map(|_| rng.sample(Alphanumeric) as char).collect();
        if candidate.chars().any(|c| c.is_ascii_lowercase())
            && candidate.chars().any(|c| c.is_ascii_uppercase())
            && candidate.chars().any(|c| c.is_ascii_digit())
        {
            return candidate;
        }
    }
}

/// 16 random bytes rendered as grouped base32, e.g. `7K2M-9QXA-...`.
pub fn recovery_code() -> String {
    let mut bytes = [0u8; 16];
    rand::rngs::OsRng.fill(&mut bytes);
    let encoded = base32_encode(&bytes);
    encoded
        .as_bytes()
        .chunks(4)
        .map(|chunk| std::str::from_utf8(chunk).unwrap_or("").to_string())
        .collect::<Vec<_>>()
        .join("-")
}

pub fn normalize_recovery_code(input: &str) -> String {
    input
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect::<String>()
        .to_ascii_uppercase()
}

fn base32_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    let mut out = String::new();
    let mut buffer: u16 = 0;
    let mut bits = 0u8;
    for &byte in bytes {
        buffer = (buffer << 8) | byte as u16;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let idx = ((buffer >> bits) & 0x1f) as usize;
            out.push(ALPHABET[idx] as char);
        }
    }
    if bits > 0 {
        let idx = ((buffer << (5 - bits)) & 0x1f) as usize;
        out.push(ALPHABET[idx] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_and_verifies() {
        let hasher = PasswordHasher::new(None);
        let hash = hasher.hash("correct horse battery").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(hasher.verify("correct horse battery", &hash));
        assert!(!hasher.verify("wrong", &hash));
    }

    #[test]
    fn pepper_changes_verification() {
        let with = PasswordHasher::new(Some(b"pepper-pepper-pepper".to_vec()));
        let without = PasswordHasher::new(None);
        let hash = with.hash("password123").unwrap();
        assert!(with.verify("password123", &hash));
        assert!(!without.verify("password123", &hash));
    }

    #[test]
    fn recovery_codes_are_grouped() {
        let code = recovery_code();
        let normalized = normalize_recovery_code(&code);
        assert_eq!(code.len(), 32); // 26 chars + 6 dashes
        assert_eq!(normalized.len(), 26);
        assert!(normalized.chars().all(|c| c.is_ascii_alphanumeric()));
    }

    #[test]
    fn temporary_password_has_required_classes() {
        let temp = temporary_password();
        assert!(temp.len() >= 12);
        assert!(temp.chars().any(|c| c.is_ascii_uppercase()));
        assert!(temp.chars().any(|c| c.is_ascii_lowercase()));
        assert!(temp.chars().any(|c| c.is_ascii_digit()));
    }
}
