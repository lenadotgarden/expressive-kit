//! API token generation and hashing. Tokens are random 256-bit secrets shown
//! once; only their SHA-256 is stored.

use sha2::{Digest, Sha256};
use std::fmt::Write;
use subtle::ConstantTimeEq;

const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// Lower-case RFC 4648 base32 without padding.
fn base32(bytes: &[u8]) -> String {
    let mut out = String::with_capacity((bytes.len() * 8).div_ceil(5));
    let (mut buf, mut bits) = (0u32, 0u32);
    for &b in bytes {
        buf = (buf << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((buf >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(ALPHABET[((buf << (5 - bits)) & 31) as usize] as char);
    }
    out
}

/// A fresh token: `prefix` (the app's, e.g. `lil_`) + 52 base32 characters (256 random bits).
pub fn generate_token(prefix: &str) -> String {
    let raw: [u8; 32] = rand::random();
    format!("{prefix}{}", base32(&raw))
}

/// A fresh pairing code: 16 base32 characters (80 random bits), typed or scanned once within minutes.
pub fn generate_pairing_code() -> String {
    let raw: [u8; 10] = rand::random();
    base32(&raw)
}

/// Lower-case hex SHA-256 of a token, the form stored in the database.
pub fn hash_token(token: &str) -> String {
    let digest = Sha256::digest(token.as_bytes());
    digest.iter().fold(String::with_capacity(64), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Lower-case hex HMAC-SHA256 of `msg` under `key` (RFC 2104). Used to sign the anchor stamped into backups.
pub fn hmac_sha256_hex(key: &[u8], msg: &str) -> String {
    const BLOCK: usize = 64;
    let mut k = [0_u8; BLOCK];
    if key.len() > BLOCK {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut inner = Sha256::new();
    inner.update(k.map(|b| b ^ 0x36));
    inner.update(msg.as_bytes());
    let inner = inner.finalize();
    let mut outer = Sha256::new();
    outer.update(k.map(|b| b ^ 0x5c));
    outer.update(inner);
    outer
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// Constant-time equality of two hex hashes.
pub fn hashes_equal(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_shape() {
        let t = generate_token("kit_");
        assert!(t.starts_with("kit_"));
        assert_eq!(t.len(), 4 + 52);
        assert!(t[4..].bytes().all(|c| ALPHABET.contains(&c)));
        assert_ne!(t, generate_token("kit_"));
    }

    #[test]
    fn hmac_matches_the_rfc_4231_vector() {
        // RFC 4231 test case 2
        assert_eq!(
            hmac_sha256_hex(b"Jefe", "what do ya want for nothing?"),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
    }

    #[test]
    fn pairing_code_shape() {
        let c = generate_pairing_code();
        assert_eq!(c.len(), 16);
        assert!(c.bytes().all(|b| ALPHABET.contains(&b)));
        assert_ne!(c, generate_pairing_code());
    }

    #[test]
    fn base32_known_vector() {
        // RFC 4648: "foobar" -> MZXW6YTBOI
        assert_eq!(base32(b"foobar"), "mzxw6ytboi");
    }

    #[test]
    fn hash_is_sha256_hex() {
        assert_eq!(
            hash_token("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(hashes_equal(&hash_token("a"), &hash_token("a")));
        assert!(!hashes_equal(&hash_token("a"), &hash_token("b")));
    }
}
