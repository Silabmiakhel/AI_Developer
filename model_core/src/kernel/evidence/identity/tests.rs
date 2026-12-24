//! TEST-UEGDI-023: evidence identity regression suite.
use super::EvidenceIdentity;
use blake2::{Blake2b512, Digest};

fn legacy_identity(book: &str, chunk: &str, body: &str) -> String {
    let mut h = Blake2b512::new();
    h.update(b"madar-evidence-v1");
    for field in [book, chunk, body] {
        h.update((field.len() as u64).to_be_bytes());
        h.update(field.as_bytes());
    }
    format!("{:x}", h.finalize())
}

#[test]
fn matches_legacy_multilingual() {
    for body in ["", "Evidence", "متن فارسی", "دري افغانستان", "العربية", "پښتو", "a\0b", "é", "e\u{301}"] {
        let id = EvidenceIdentity::derive("book", "chunk", body);
        assert_eq!(id.to_hex(), legacy_identity("book", "chunk", body));
        assert_eq!(EvidenceIdentity::from_hex(&id.to_hex()), Ok(id));
    }
}

#[test]
fn all_byte_values_roundtrip() {
    for block in 0..4 {
        let bytes = std::array::from_fn(|i| (block * 64 + i) as u8);
        let id = EvidenceIdentity::from_bytes(bytes);
        let hex = id.to_hex();
        assert_eq!(hex.len(), 128);
        assert_eq!(hex, bytes.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(""));
        assert_eq!(EvidenceIdentity::from_hex(&hex), Ok(id));
        assert_eq!(id.as_bytes(), &bytes);
    }
}

#[test]
fn rejects_invalid_hex() {
    for len in [0, 1, 127, 129, 256] {
        assert!(EvidenceIdentity::from_hex(&"0".repeat(len)).is_err());
    }
    for bad in ['G', 'g', 'A', ' ', '\0'] {
        for pos in [0, 1, 126, 127] {
            let mut input = "0".repeat(128);
            input.replace_range(pos..pos+1, &bad.to_string());
            assert!(EvidenceIdentity::from_hex(&input).is_err());
        }
    }
    assert!(EvidenceIdentity::from_hex(&"é".repeat(64)).is_err());
}

#[test]
fn dependency_and_field_boundaries() {
    let id = EvidenceIdentity::derive("a", "b", "متن");
    assert_eq!(id, EvidenceIdentity::derive("a", "b", "متن"));
    assert_ne!(id, EvidenceIdentity::derive("x", "b", "متن"));
    assert_ne!(id, EvidenceIdentity::derive("a", "c", "متن"));
    assert_ne!(id, EvidenceIdentity::derive("a", "b", "متن جدید"));
    assert_ne!(EvidenceIdentity::derive("ab", "c", "d"), EvidenceIdentity::derive("a", "bc", "d"));
}
