//! 加密容器：口令派生密钥、随机 nonce、GCM 加解密与整体读写。

use super::*;
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};

/// 加密容器头：`OMENC`，后跟 12 字节 nonce，再跟 GCM 密文（含认证 tag）。
pub(crate) const ENC_MAGIC: [u8; 5] = *b"OMENC";
const NONCE_LEN: usize = 12;

/// 由口令派生 AES-256 密钥：口令经 SHA-256 得到固定 32 字节。
fn derive_key(password: &str) -> Key<Aes256Gcm> {
    let digest = Sha256::digest(password.as_bytes());
    *Key::<Aes256Gcm>::from_slice(&digest)
}

/// 生成 12 字节 nonce：UNIX 纳秒前 8 字节（大端）+ 进程号后 4 字节（大端）。
fn fresh_nonce() -> Vec<u8> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos() as u64)
        .unwrap_or(0);
    let pid = std::process::id();
    let mut nonce = Vec::with_capacity(NONCE_LEN);
    nonce.extend_from_slice(&nanos.to_be_bytes());
    nonce.extend_from_slice(&pid.to_be_bytes());
    nonce
}

/// 把明文加密成 `OMENC | nonce(12) | ciphertext(含 tag)`。
fn encrypt_bytes(plaintext: &[u8], password: &str) -> Result<Vec<u8>, IoError> {
    let cipher = Aes256Gcm::new(&derive_key(password));
    let nonce_bytes = fresh_nonce();
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|error| IoError::Encryption(error.to_string()))?;
    let mut buffer = Vec::with_capacity(ENC_MAGIC.len() + NONCE_LEN + ciphertext.len());
    buffer.extend_from_slice(&ENC_MAGIC);
    buffer.extend_from_slice(&nonce_bytes);
    buffer.extend_from_slice(&ciphertext);
    Ok(buffer)
}

/// 解密 `OMENC | nonce(12) | ciphertext`；口令错误或文件被篡改时由 GCM 认证失败报错。
fn decrypt_bytes(encrypted: &[u8], password: &str) -> Result<Vec<u8>, IoError> {
    let header = ENC_MAGIC.len() + NONCE_LEN;
    if encrypted.len() < header {
        return Err(IoError::Encryption(
            "encrypted file is too short".to_owned(),
        ));
    }
    if !encrypted.starts_with(&ENC_MAGIC) {
        return Err(IoError::Encryption(
            "file is not an encrypted openmind document".to_owned(),
        ));
    }
    let nonce = Nonce::from_slice(&encrypted[ENC_MAGIC.len()..header]);
    let ciphertext = &encrypted[header..];
    let cipher = Aes256Gcm::new(&derive_key(password));
    cipher
        .decrypt(nonce, ciphertext)
        .map_err(|_| IoError::Encryption("wrong password or file corrupted".to_owned()))
}

/// 写入 AES-256-GCM 加密的 `.omind`。先写临时文件再原子替换。
pub fn save_document_encrypted(
    path: impl AsRef<Path>,
    document: &Document,
    password: &str,
) -> Result<SaveReport, IoError> {
    if password.is_empty() {
        return Err(IoError::Encryption("password must not be empty".to_owned()));
    }
    let path = path.as_ref();
    let plaintext = build_omind_bytes(document, env!("CARGO_PKG_VERSION"))?;
    let bytes = encrypt_bytes(&plaintext, password)?;
    let temporary = temporary_path(path);
    fs::write(&temporary, &bytes)?;
    fs::rename(&temporary, path)?;

    Ok(SaveReport {
        path: path.to_path_buf(),
        bytes: fs::metadata(path)?.len(),
        topic_count: document.topic_count(),
        container: Container::Encrypted,
    })
}

/// 用口令读取加密文档。解密成功后仍走与普通文件相同的校验与迁移流程。
pub fn load_document_encrypted(
    path: impl AsRef<Path>,
    password: &str,
) -> Result<LoadedDocument, IoError> {
    let path = path.as_ref();
    let encrypted = fs::read(path)?;
    let plaintext = decrypt_bytes(&encrypted, password)?;
    let mut loaded = parse_bytes(&plaintext)?;
    loaded.container = Container::Encrypted;
    loaded.bytes = encrypted.len() as u64;
    Ok(loaded)
}
