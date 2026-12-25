//! Where the database key comes from. The kit never stores a key: it reads one from a file, a systemd credential or the
//! environment of the process and hands it to SQLCipher.
//!
//! The key is 32 random bytes written as 64 hex characters (a SQLCipher raw key, no passphrase derivation cost on
//! every open). Generate one with `openssl rand -hex 32`, keep it outside the data directory (systemd
//! `LoadCredential=` from a sops secret), rotate it with `Store::rekey`.

use crate::error::{Error, Result};
use std::path::{Path, PathBuf};

/// A place to read the key from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeySource {
    /// A file holding the hex key (trailing whitespace ignored). Must not be readable by group or others on Unix.
    File(PathBuf),
    /// A systemd credential: `$CREDENTIALS_DIRECTORY/<name>`.
    Credential(String),
    /// An environment variable holding the hex key (discouraged: environments leak).
    Env(String),
}

/// Whether `s` is a SQLCipher raw key: exactly 64 hex characters.
pub fn is_raw_key(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn read_file(p: &Path) -> Result<String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(p)?.permissions().mode();
        if mode & 0o077 != 0 && std::env::var_os("CREDENTIALS_DIRECTORY").is_none() {
            return Err(Error::Invalid(format!(
                "{} is readable by group or others (mode {:o}); chmod 600 it",
                p.display(),
                mode & 0o777
            )));
        }
    }
    Ok(std::fs::read_to_string(p)?.trim().to_owned())
}

/// Read and validate a key.
pub fn read_key(source: &KeySource) -> Result<String> {
    let key = match source {
        KeySource::File(p) => read_file(p)?,
        KeySource::Credential(name) => {
            let dir = std::env::var_os("CREDENTIALS_DIRECTORY").ok_or_else(|| {
                Error::Invalid("CREDENTIALS_DIRECTORY is not set (not started by systemd?)".into())
            })?;
            read_file(&Path::new(&dir).join(name))?
        }
        KeySource::Env(var) => std::env::var(var)
            .map_err(|_| Error::Invalid(format!("environment variable {var} is not set")))?
            .trim()
            .to_owned(),
    };
    if is_raw_key(&key) {
        Ok(key)
    } else {
        Err(Error::Invalid(
            "the database key must be 64 hexadecimal characters (32 bytes)".into(),
        ))
    }
}

/// The value of `PRAGMA key` for `key`: `x'<hex>'` for a raw key, the text itself for a passphrase.
pub fn pragma_value(key: &str) -> String {
    if is_raw_key(key) {
        format!("x'{key}'")
    } else {
        key.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_keys_are_64_hex_characters() {
        assert!(is_raw_key(&"ab".repeat(32)));
        assert!(!is_raw_key(&"ab".repeat(31)));
        assert!(!is_raw_key(&"zz".repeat(32)));
        assert_eq!(
            pragma_value(&"0f".repeat(32)),
            format!("x'{}'", "0f".repeat(32))
        );
        assert_eq!(pragma_value("a passphrase"), "a passphrase");
    }

    #[cfg(unix)]
    #[test]
    fn key_file_must_be_private_and_well_formed() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("kit-key-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("key");
        std::fs::write(&f, format!("{}\n", "cd".repeat(32))).unwrap();
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
        // the permissions guard is skipped under systemd credentials; the test process is not
        if std::env::var_os("CREDENTIALS_DIRECTORY").is_none() {
            assert!(
                read_key(&KeySource::File(f.clone())).is_err(),
                "world readable"
            );
        }
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(
            read_key(&KeySource::File(f.clone())).unwrap(),
            "cd".repeat(32)
        );
        std::fs::write(&f, "short").unwrap();
        assert!(read_key(&KeySource::File(f)).is_err(), "malformed");
        assert!(read_key(&KeySource::Env("KIT_SURELY_UNSET_VAR".into())).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
