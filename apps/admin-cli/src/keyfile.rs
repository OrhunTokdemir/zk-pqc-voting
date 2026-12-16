// SPDX-License-Identifier: MIT OR Apache-2.0

//! The administration's key file: the 32-byte ML-DSA-65 seed, encrypted under a password.
//!
//! ```text
//! key  = Argon2id(password, salt, memory, iterations, lanes)          32 bytes
//! file = JSON { format, public_key, kdf {…, salt}, cipher, sealed_seed }
//! sealed_seed = AES-256-GCM(key, random nonce, seed; AAD = every other field)
//! ```
//!
//! - The other fields are authenticated with the seed: a file whose parameters or public key were changed
//!   does not open. A wrong password and a changed file look the same.
//! - The file is created with mode 0600 and never overwritten; it is refused if others can read it.
//! - The parameters read from a file have upper bounds, so a changed file cannot make the tool take all
//!   memory before the change is noticed.
//! - Nobody can recover the key without the password. The public key is written beside it
//!   (`<file>.pub`), for the servers' `ADMIN_MLDSA_PUBLIC_KEY_FILE`.

use std::fs::{DirBuilder, File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;
use zkv_core::codec::to_canonical_bytes;
use zkv_pq_crypto::kdf::{Argon2Params, derive_key};
use zkv_pq_crypto::mldsa::{PublicKey, Seed, SigningKey};
use zkv_pq_crypto::{aead, hash};

/// The only format there is.
pub const FORMAT: &str = "zkv-admin-key/v1";
/// Shortest password accepted for a new file. There is no server that could slow down guessing: whoever has
/// the file can try passwords at full speed.
pub const MIN_PASSWORD_CHARS: usize = 12;

/// Cost of a new file: 64 MiB, three passes, one lane (about 0.1 s here). Above the OWASP minimum.
const MEMORY_KIB: u32 = 64 * 1024;
const ITERATIONS: u32 = 3;
const LANES: u32 = 1;
/// Highest cost accepted from a file: 1 GiB, 16 passes, 8 lanes.
const MAX_MEMORY_KIB: u32 = 1024 * 1024;
const MAX_ITERATIONS: u32 = 16;
const MAX_LANES: u32 = 8;
/// A key file is about 3 KB.
const MAX_FILE: u64 = 64 * 1024;

const SEED_LEN: usize = 32;
const SALT_LEN: usize = 16;
const KDF: &str = "argon2id";
/// Argon2's version 1.3.
const KDF_VERSION: u32 = 0x13;
const CIPHER: &str = "aes-256-gcm";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Kdf {
    algorithm: String,
    version: u32,
    memory_kib: u32,
    iterations: u32,
    lanes: u32,
    /// Lowercase hex of 16 random bytes.
    salt: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct KeyFile {
    format: String,
    public_key: PublicKey,
    kdf: Kdf,
    cipher: String,
    /// Lowercase hex: nonce ‖ ciphertext ‖ tag.
    sealed_seed: String,
}

impl KeyFile {
    /// Every field but the sealed seed, in one unambiguous encoding (lengths before texts).
    fn associated_data(&self) -> Result<Vec<u8>, String> {
        to_canonical_bytes(&(&self.format, &self.public_key, &self.kdf, &self.cipher))
            .map_err(|e| e.to_string())
    }

    fn key(&self, password: &str) -> Result<Zeroizing<[u8; 32]>, String> {
        let bad = |what: &str| format!("the key file's {what} is not supported");
        let k = &self.kdf;
        if k.algorithm != KDF || k.version != KDF_VERSION {
            return Err(bad("key derivation"));
        }
        if k.memory_kib > MAX_MEMORY_KIB || k.iterations > MAX_ITERATIONS || k.lanes > MAX_LANES {
            return Err(bad("key derivation cost"));
        }
        let cost = Argon2Params::new(k.memory_kib, k.iterations, k.lanes)
            .map_err(|_| bad("key derivation cost"))?;
        let salt = hex::decode(&k.salt).map_err(|_| bad("salt"))?;
        derive_key(&cost, password.as_bytes(), &salt).map_err(|_| bad("salt"))
    }
}

/// Why `password` is not accepted for a new file, if it is not.
pub fn password_is_weak(password: &str) -> bool {
    password.chars().count() < MIN_PASSWORD_CHARS
}

/// Where the public key of the key file `path` is written: `<path>.pub`.
pub fn public_key_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".pub");
    name.into()
}

/// Creates the folder (mode 0700) of a file that is not there yet.
fn create_folder(path: &Path) -> Result<(), String> {
    let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return Ok(());
    };
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder
        .create(folder)
        .map_err(|e| format!("{}: {}", folder.display(), e.kind()))
}

/// Writes a file that must not exist yet, with `mode`, and waits until it is on the disk.
fn create_file(path: &Path, mode: u32, bytes: &[u8]) -> Result<(), String> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(mode);
    }
    let said = |e: std::io::Error| match e.kind() {
        std::io::ErrorKind::AlreadyExists => {
            format!("{}: exists already; nothing was changed", path.display())
        }
        kind => format!("{}: {kind}", path.display()),
    };
    let mut file: File = options.open(path).map_err(said)?;
    file.write_all(bytes).map_err(said)?;
    file.sync_all().map_err(said)
}

/// Makes a new key, writes it encrypted to `path` and its public key to `<path>.pub`. Refuses to
/// overwrite either.
pub fn create(path: &Path, password: &str) -> Result<PublicKey, String> {
    let mut seed = Zeroizing::new([0u8; SEED_LEN]);
    getrandom::fill(seed.as_mut()).map_err(|_| "no random numbers from the operating system")?;
    create_from(path, password, &seed)
}

/// [`create`] with a given seed. Only the tests use it, with public test seeds: a key is never typed in.
pub fn create_from(
    path: &Path,
    password: &str,
    seed: &[u8; SEED_LEN],
) -> Result<PublicKey, String> {
    if password_is_weak(password) {
        return Err(format!(
            "the password needs at least {MIN_PASSWORD_CHARS} characters"
        ));
    }
    let public = public_key_path(path);
    for p in [path, &public] {
        if p.symlink_metadata().is_ok() {
            return Err(format!(
                "{}: exists already; nothing was changed",
                p.display()
            ));
        }
    }
    let public_key = SigningKey::from_seed(&Seed::from_bytes(*seed))
        .map_err(|_| "the key cannot be derived")?
        .public_key()
        .clone();
    let mut salt = [0u8; SALT_LEN];
    getrandom::fill(&mut salt).map_err(|_| "no random numbers from the operating system")?;
    let mut file = KeyFile {
        format: FORMAT.into(),
        public_key,
        kdf: Kdf {
            algorithm: KDF.into(),
            version: KDF_VERSION,
            memory_kib: MEMORY_KIB,
            iterations: ITERATIONS,
            lanes: LANES,
            salt: hex::encode(salt),
        },
        cipher: CIPHER.into(),
        sealed_seed: String::new(),
    };
    let key = file.key(password)?;
    file.sealed_seed = hex::encode(
        aead::seal(&key, &file.associated_data()?, seed).map_err(|_| "encryption failed")?,
    );
    let mut json = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
    json.push(b'\n');
    create_folder(path)?;
    create_file(path, 0o600, &json)?;
    create_file(
        &public,
        0o644,
        format!("{}\n", file.public_key.to_base64()).as_bytes(),
    )?;
    Ok(file.public_key)
}

/// Opens the key file with `password`.
pub fn open(path: &Path, password: &str) -> Result<SigningKey, String> {
    let name = path.display();
    let size = std::fs::metadata(path)
        .map_err(|e| format!("{name}: {} (admin-cli keygen makes one)", e.kind()))?
        .len();
    if size > MAX_FILE {
        return Err(format!("{name}: not a key file"));
    }
    let bytes = zkv_config::read_secret_file(path, &name.to_string())
        .map_err(|e| e.message().to_owned())?;
    let file: KeyFile =
        serde_json::from_slice(&bytes).map_err(|_| format!("{name}: not a key file"))?;
    if file.format != FORMAT || file.cipher != CIPHER {
        return Err(format!("{name}: an unknown key file format"));
    }
    let sealed = hex::decode(&file.sealed_seed).map_err(|_| format!("{name}: not a key file"))?;
    let key = file.key(password)?;
    let seed = aead::open(&key, &file.associated_data()?, &sealed)
        .map_err(|_| format!("{name}: wrong password, or the file was changed"))?;
    let key = Seed::from_slice(&seed)
        .and_then(|seed| SigningKey::from_seed(&seed))
        .map_err(|_| format!("{name}: not an ML-DSA-65 seed"))?;
    if key.public_key() != &file.public_key {
        return Err(format!("{name}: the public key is not the key's own"));
    }
    Ok(key)
}

/// SHA-256 of a public key, lowercase hex: what two people compare.
pub fn fingerprint(key: &PublicKey) -> String {
    hex::encode(hash::sha256(key.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PASSWORD: &str = "a long enough password";
    /// A public test seed.
    const SEED: [u8; 32] = [0x5A; 32];

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("zkv-admin-cli-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            Self(path)
        }
        fn file(&self) -> PathBuf {
            self.0.join("keys/admin-key.json")
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_key_file_opens_only_with_its_password() {
        let folder = Folder::new("open");
        let path = folder.file();
        let public = create_from(&path, PASSWORD, &SEED).unwrap();
        let key = open(&path, PASSWORD).unwrap();
        assert_eq!(key.public_key(), &public);
        let same = SigningKey::from_seed(&Seed::from_bytes(SEED)).unwrap();
        assert_eq!(same.public_key(), &public);

        // The public key beside it is what the servers read.
        let text = std::fs::read_to_string(public_key_path(&path)).unwrap();
        assert_eq!(PublicKey::from_base64(text.trim()).unwrap(), public);

        // The seed is nowhere in the file, in no common spelling.
        let file = std::fs::read_to_string(&path).unwrap();
        assert!(!file.contains(&hex::encode(SEED)) && !file.contains(PASSWORD));

        let e = open(&path, "another password!").err().unwrap();
        assert!(e.contains("wrong password"), "{e}");
        assert!(open(&path, "").is_err());
    }

    #[test]
    fn a_new_key_is_random_and_overwrites_nothing() {
        let folder = Folder::new("create");
        let path = folder.file();
        let first = create(&path, PASSWORD).unwrap();
        let before = std::fs::read(&path).unwrap();
        assert!(create(&path, PASSWORD).unwrap_err().contains("exists"));
        assert_eq!(std::fs::read(&path).unwrap(), before);
        // A leftover public key is not overwritten either, and then no private key is made.
        std::fs::remove_file(&path).unwrap();
        assert!(create(&path, PASSWORD).unwrap_err().contains("exists"));
        assert!(!path.exists());
        std::fs::remove_file(public_key_path(&path)).unwrap();
        assert_ne!(create(&path, PASSWORD).unwrap(), first);

        let other = folder.0.join("weak.json");
        assert!(
            create(&other, "elevenchars")
                .unwrap_err()
                .contains("at least 12")
        );
        assert!(!other.exists());
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_can_read_it() {
        use std::os::unix::fs::PermissionsExt as _;
        let folder = Folder::new("mode");
        let path = folder.file();
        create_from(&path, PASSWORD, &SEED).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&path), 0o600);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        let e = open(&path, PASSWORD).err().unwrap();
        assert!(e.contains("chmod 600"), "{e}");
    }

    #[test]
    fn a_changed_file_does_not_open() {
        let folder = Folder::new("changed");
        let path = folder.file();
        create_from(&path, PASSWORD, &SEED).unwrap();
        let good: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let other = SigningKey::from_seed(&Seed::from_bytes([1; 32])).unwrap();
        type Change<'a> = Box<dyn Fn(&mut serde_json::Value) + 'a>;
        let changes: Vec<(&str, Change)> = vec![
            (
                "format",
                Box::new(|v| v["format"] = "zkv-admin-key/v2".into()),
            ),
            (
                "public key",
                Box::new(|v| v["public_key"] = other.public_key().to_base64().into()),
            ),
            // Cheaper to guess, if it opened.
            (
                "memory",
                Box::new(|v| v["kdf"]["memory_kib"] = 19_456.into()),
            ),
            (
                "iterations",
                Box::new(|v| v["kdf"]["iterations"] = 2.into()),
            ),
            // Too cheap and too expensive are refused before anything is computed.
            ("weak", Box::new(|v| v["kdf"]["memory_kib"] = 8.into())),
            (
                "all memory",
                Box::new(|v| v["kdf"]["memory_kib"] = u32::MAX.into()),
            ),
            (
                "salt",
                Box::new(|v| v["kdf"]["salt"] = "00".repeat(16).into()),
            ),
            (
                "no salt",
                Box::new(|v| v["kdf"]["salt"] = String::new().into()),
            ),
            ("cipher", Box::new(|v| v["cipher"] = "none".into())),
            (
                "sealed seed",
                Box::new(|v| {
                    let mut s = v["sealed_seed"].as_str().unwrap().to_owned();
                    let last = if s.pop() == Some('0') { '1' } else { '0' };
                    s.push(last);
                    v["sealed_seed"] = s.into();
                }),
            ),
            ("one more field", Box::new(|v| v["note"] = "x".into())),
        ];
        for (what, change) in changes {
            let mut v = good.clone();
            change(&mut v);
            std::fs::write(&path, serde_json::to_vec(&v).unwrap()).unwrap();
            assert!(open(&path, PASSWORD).is_err(), "{what}");
        }
        std::fs::write(&path, serde_json::to_vec(&good).unwrap()).unwrap();
        assert!(open(&path, PASSWORD).is_ok());
    }
}
