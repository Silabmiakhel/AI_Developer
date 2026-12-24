//! FN-UEGDI-024: binary evidence identity, preserving the v1 byte contract.
use blake2::{Blake2b512, Digest};

pub(super) fn digest(book: &str, chunk: &str, body: &str) -> [u8; 64] {
    let mut h = Blake2b512::new();
    h.update(b"madar-evidence-v1");
    for field in [book, chunk, body] {
        h.update((field.len() as u64).to_be_bytes());
        h.update(field.as_bytes());
    }
    h.finalize().into()
}
