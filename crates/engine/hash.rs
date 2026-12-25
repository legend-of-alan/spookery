//! Blake2s, as raw bytes, as hex, or as hex tagged `blake2s:`.

use blake2::{Blake2s256, Digest};

pub(crate) fn compute_blake2s_256(bytes: &[u8]) -> [u8; 32] {
    Blake2s256::digest(bytes).into()
}

/// The Blake2s of `bytes` as 64 lowercase hex digits.
pub fn compute_blake2s_hex(bytes: &[u8]) -> String {
    compute_blake2s_256(bytes)
        .map(|b| format!("{b:02x}"))
        .concat()
}

/// The first 16 hex digits of the Blake2s of `bytes`.
pub(crate) fn compute_blake2s_short_hex(bytes: &[u8]) -> String {
    let mut hex = compute_blake2s_hex(bytes);
    hex.truncate(16);
    hex
}

#[cfg_attr(not(feature = "testing"), expect(unreachable_pub))]
pub fn compute_blake2s_tagged(bytes: &[u8]) -> String {
    format!("blake2s:{}", compute_blake2s_hex(bytes))
}
