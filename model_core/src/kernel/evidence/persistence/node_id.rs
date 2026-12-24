//! FN-UEGDI-029: durable graph node identity, distinct from runtime NodeId.
use std::num::NonZeroU64;

#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PersistentNodeId(NonZeroU64);

impl PersistentNodeId {
    pub const fn new(value: u64) -> Option<Self> {
        match NonZeroU64::new(value) {
            Some(id) => Some(Self(id)),
            None => None,
        }
    }

    /// FN-UEGDI-042: borrow the validated native identity without conversion.
    pub(super) const fn as_nonzero(&self) -> &NonZeroU64 { &self.0 }

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_zero_and_preserves_full_unsigned_range() {
        assert_eq!(PersistentNodeId::new(0), None);
        for value in [1, u32::MAX as u64, u32::MAX as u64 + 1, u64::MAX] {
            assert_eq!(PersistentNodeId::new(value).unwrap().get(), value);
        }
    }

    #[test]
    fn compact_optional_layout() {
        assert_eq!(std::mem::size_of::<PersistentNodeId>(), 8);
        assert_eq!(std::mem::size_of::<Option<PersistentNodeId>>(), 8);
    }
}
