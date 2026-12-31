use sha2::Digest;

pub(crate) mod compression;
pub(crate) mod headers;
pub(crate) mod route;

/// Produce a hexadecimal-encoded sha256 hash of some data.
pub(crate) fn sha256_digest(data: impl AsRef<[u8]>) -> String {
    hex::encode(sha2::Sha256::digest(data))
}