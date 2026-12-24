//! FN-UEGDI-027: typed persistent evidence identity (v1).
mod codec;
mod digest;

/// Full BLAKE2b-512 identity, independent of process-local graph node IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct EvidenceIdentity([u8; 64]);

impl EvidenceIdentity {
    pub fn derive(book: &str, chunk: &str, body: &str) -> Self {
        Self(digest::digest(book, chunk, body))
    }

    pub fn from_bytes(bytes: [u8; 64]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 64] {
        &self.0
    }

    pub fn from_hex(hex: &str) -> Result<Self, &'static str> {
        codec::decode(hex).map(Self)
    }

    pub fn to_hex(&self) -> String {
        codec::encode(&self.0)
    }
}

#[cfg(test)]
mod tests;
