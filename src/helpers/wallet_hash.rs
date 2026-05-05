use sha2::{Digest, Sha256};

pub fn hash_wallet(address: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(address.trim().to_lowercase().as_bytes());
    let bytes = hasher.finalize();
    hex_encode(&bytes)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8] = b"0123456789abcdef";
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        s.push(HEX[(b >> 4) as usize] as char);
        s.push(HEX[(b & 0xf) as usize] as char);
    }
    s
}
