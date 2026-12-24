//! FN-UEGDI-030: byte-exact logical identity, independent of content versions.
use super::node_kind::NodeKind;

pub const MAX_NAMESPACE_BYTES: usize = 64;
pub const MAX_LOCAL_KEY_BYTES: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LogicalKey<'a> {
    kind: NodeKind,
    namespace: &'a str,
    local_key: &'a str,
}

impl<'a> LogicalKey<'a> {
    pub fn new(kind: NodeKind, namespace: &'a str, local_key: &'a str) -> Result<Self, &'static str> {
        if namespace.is_empty() || namespace.len() > MAX_NAMESPACE_BYTES {
            return Err("invalid namespace length");
        }
        if local_key.is_empty() || local_key.len() > MAX_LOCAL_KEY_BYTES {
            return Err("invalid local key length");
        }
        if namespace.chars().any(char::is_control) || local_key.chars().any(char::is_control) {
            return Err("control character in logical key");
        }
        Ok(Self { kind, namespace, local_key })
    }

    pub const fn kind(&self) -> NodeKind { self.kind }
    pub const fn namespace(&self) -> &'a str { self.namespace }
    pub const fn local_key(&self) -> &'a str { self.local_key }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_limits_and_invalid_inputs() {
        let ns = "a".repeat(64);
        let key = "ب".repeat(64);
        let id = LogicalKey::new(NodeKind::Skill, &ns, &key).unwrap();
        assert_eq!(id.kind(), NodeKind::Skill);
        assert_eq!(id.namespace(), ns);
        assert_eq!(id.local_key(), key);
        assert!(LogicalKey::new(NodeKind::Skill, &"a".repeat(65), "x").is_err());
        assert!(LogicalKey::new(NodeKind::Skill, "ns", &"ب".repeat(65)).is_err());
        for invalid in ["", "a\0b", "a\nb"] {
            assert!(LogicalKey::new(NodeKind::Skill, invalid, "x").is_err());
            assert!(LogicalKey::new(NodeKind::Skill, "ns", invalid).is_err());
        }
    }

    #[test]
    fn scoped_and_byte_exact() {
        let key = |kind, ns, value| LogicalKey::new(kind, ns, value).unwrap();
        let a = key(NodeKind::Skill, "ns", "é");
        assert_ne!(a, key(NodeKind::Skill, "ns", "e\u{301}"));
        assert_ne!(a, key(NodeKind::Skill, "NS", "é"));
        assert_ne!(a, key(NodeKind::Experience, "ns", "é"));
        assert_ne!(key(NodeKind::Skill, "ab", "c"), key(NodeKind::Skill, "a", "bc"));
    }
}
