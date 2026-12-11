//! 加密：端到端（X25519 密钥协商 + AES-256-GCM）与本地落盘加密。
//!
//! - 传输：双方各有 X25519 静态密钥对（公钥随 UDP 广播分发），
//!   发送方用 `X25519(本机私钥, 对方公钥)` 经 SHA-256 派生对称密钥，
//!   消息体加 `LSE1:` 前缀 + base64(nonce ‖ 密文) 发出去，
//!   接收方用同一派生密钥解开；老版本/网页设备仍是明文，天然兼容。
//! - 存储：`chats.db` 里的文字用 `store.key`（数据目录下的本地密钥）加密，
//!   库文件里不再有明文；`storage_open` 对不带前缀的旧数据原样放行。

use std::path::PathBuf;
use std::sync::OnceLock;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine;
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};
use x25519_dalek::{PublicKey, StaticSecret};

/// 密文前缀：接收端/读库端靠它识别「这是加密的」
pub const MARKER: &str = "LSE1:";

/// 生成一对 X25519 密钥，返回 `(私钥 hex, 公钥 hex)`
pub fn keypair() -> (String, String) {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    let secret = StaticSecret::from(bytes);
    let public = PublicKey::from(&secret);

    (to_hex(&secret.to_bytes()), to_hex(public.as_bytes()))
}

/// 双方派生共享对称密钥：SHA-256(X25519(私钥, 公钥))
pub fn shared_key(sk_hex: &str, pk_hex: &str) -> Option<[u8; 32]> {
    let sk = from_hex32(sk_hex)?;
    let pk = from_hex32(pk_hex)?;
    let shared = StaticSecret::from(sk).diffie_hellman(&PublicKey::from(pk));
    let digest = Sha256::digest(shared.as_bytes());
    let mut key = [0u8; 32];
    key.copy_from_slice(&digest);

    Some(key)
}

/// 加密成 `LSE1:` + base64(nonce ‖ 密文)
pub fn seal(key: &[u8; 32], plaintext: &str) -> Option<String> {
    let cipher = Aes256Gcm::new(key.into());

    let mut nonce = [0u8; 12];
    OsRng.fill_bytes(&mut nonce);
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce), plaintext.as_bytes())
        .ok()?;

    let mut blob = Vec::with_capacity(12 + ciphertext.len());
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ciphertext);

    Some(format!("{MARKER}{}", B64.encode(blob)))
}

/// 解开 [`seal`] 的密文；不带前缀的内容按明文放行（兼容旧数据）
pub fn open(key: &[u8; 32], payload: &str) -> Option<String> {
    let rest = payload.strip_prefix(MARKER)?;
    let blob = B64.decode(rest).ok()?;

    if blob.len() <= 12 {
        return None;
    }

    let (nonce, ciphertext) = blob.split_at(12);
    let cipher = Aes256Gcm::new(key.into());
    let plaintext = cipher.decrypt(Nonce::from_slice(nonce), ciphertext).ok()?;

    String::from_utf8(plaintext).ok()
}

/* ---------- 落盘加密：数据目录下的 store.key ---------- */

/// 存储密钥：首次生成 32 字节写进 `store.key`，之后一直用它。
/// 密钥不进数据库，库文件丢了/换了机器都读不出原文。
fn storage_key() -> &'static [u8; 32] {
    static KEY: OnceLock<[u8; 32]> = OnceLock::new();

    KEY.get_or_init(|| {
        let path = storage_key_path();

        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Some(key) = from_hex32(text.trim()) {
                return key;
            }
        }

        let mut key = [0u8; 32];
        OsRng.fill_bytes(&mut key);
        let _ = std::fs::write(&path, to_hex(&key));
        key
    })
}

fn storage_key_path() -> PathBuf {
    crate::settings::app_dir().join("store.key")
}

/// 落库前加密一段文字；空串原样返回
pub fn storage_seal(text: &str) -> String {
    if text.is_empty() {
        return text.to_owned();
    }

    match seal(storage_key(), text) {
        Some(sealed) => sealed,
        None => text.to_owned(),
    }
}

/// 读库后解密；不是密文（旧版本数据）原样返回
pub fn storage_open(text: &str) -> String {
    if !text.starts_with(MARKER) {
        return text.to_owned();
    }

    open(storage_key(), text).unwrap_or_else(|| "[加密内容]".to_owned())
}

/* ---------- hex 小工具 ---------- */

fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// 解出 32 字节；非法输入返回 None
fn from_hex32(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }

    let mut key = [0u8; 32];

    for (index, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).ok()?;
    }

    Some(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keypair_is_hex_and_distinct() {
        let (sk, pk) = keypair();

        assert_eq!(sk.len(), 64);
        assert_eq!(pk.len(), 64);
        assert_ne!(sk, pk);
        assert!(from_hex32(&pk).is_some());
    }

    #[test]
    fn shared_keys_match_on_both_sides() {
        let (sk_a, pk_a) = keypair();
        let (sk_b, pk_b) = keypair();

        let key_a = shared_key(&sk_a, &pk_b).unwrap();
        let key_b = shared_key(&sk_b, &pk_a).unwrap();

        assert_eq!(key_a, key_b);
    }

    #[test]
    fn seal_open_roundtrip() {
        let key = [7u8; 32];
        let sealed = seal(&key, "端到端加密的悄悄话 🔒").unwrap();

        assert!(sealed.starts_with(MARKER));
        assert!(!sealed.contains("悄悄话"));
        assert_eq!(open(&key, &sealed).as_deref(), Some("端到端加密的悄悄话 🔒"));
    }

    #[test]
    fn open_rejects_wrong_key_and_garbage() {
        let sealed = seal(&[1u8; 32], "秘密").unwrap();

        assert_eq!(open(&[2u8; 32], &sealed), None);
        assert_eq!(open(&[1u8; 32], "LSE1:not-base64!!"), None);
        assert_eq!(open(&[1u8; 32], "普通明文"), None);
    }

    #[test]
    fn storage_roundtrip_and_plaintext_passthrough() {
        let sealed = storage_seal("落盘加密");

        assert!(sealed.starts_with(MARKER));
        assert_eq!(storage_open(&sealed), "落盘加密");
        // 旧版明文行：原样返回
        assert_eq!(storage_open("旧版明文"), "旧版明文");
        assert_eq!(storage_seal(""), "");
    }

    #[test]
    fn bad_hex_is_rejected() {
        assert_eq!(shared_key("nothex", &keypair().1), None);
        assert_eq!(shared_key("abc", &keypair().1), None);
    }
}
