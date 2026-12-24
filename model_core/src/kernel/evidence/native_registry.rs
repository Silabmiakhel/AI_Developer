//! FN-UEGDI-040: native numeric identity registry.
use std::{collections::HashMap, num::NonZeroU64};
use super::{interning::NodeId, registry_contract::RegistryContract};

pub(super) struct NativeRegistry {
    by_key: HashMap<NonZeroU64, NodeId>,
    keys: Vec<NonZeroU64>,
    limit: usize,
    budget: usize,
}

impl RegistryContract for NativeRegistry {
    type Key = NonZeroU64;
    type OwnedKey = NonZeroU64;

    fn new(limit: usize, budget: usize) -> Self {
        Self { by_key: HashMap::new(), keys: Vec::new(), limit, budget }
    }
    fn lookup(&self, key: &Self::Key) -> Option<NodeId> {
        self.by_key.get(key).copied()
    }
    fn resolve_owned(&self, id: NodeId) -> Option<Self::OwnedKey> {
        self.keys.get(id.index()).copied()
    }
    fn key_bytes(_: &Self::Key) -> Result<usize, &'static str> {
        Ok(std::mem::size_of::<NonZeroU64>())
    }
    fn intern(&mut self, key: &Self::Key) -> Result<NodeId, &'static str> {
        if let Some(id) = self.lookup(key) { return Ok(id); }
        if self.keys.len() >= self.limit { return Err("node capacity"); }
        let id = NodeId::from_index(self.keys.len())?;
        let bytes = self.keys.len().checked_add(1)
            .and_then(|n| n.checked_mul(std::mem::size_of::<NonZeroU64>()))
            .ok_or("byte overflow")?;
        if bytes > self.budget { return Err("identity budget"); }
        self.keys.try_reserve(1).map_err(|_| "allocation")?;
        self.by_key.try_reserve(1).map_err(|_| "allocation")?;
        self.keys.push(*key);
        self.by_key.insert(*key, id);
        Ok(id)
    }
    fn memory_counts(&self) -> (usize, usize, usize) {
        (self.keys.len() * std::mem::size_of::<NonZeroU64>(), self.keys.capacity(), self.by_key.capacity())
    }
    fn validate(&self) -> Result<usize, &'static str> {
        if self.keys.len() > self.limit { return Err("node capacity"); }
        if self.keys.len() != self.by_key.len() { return Err("registry cardinality"); }
        if self.memory_counts().0 > self.budget { return Err("identity budget"); }
        for (i, key) in self.keys.iter().enumerate() {
            if self.lookup(key) != Some(NodeId::from_index(i)?) { return Err("registry mapping"); }
        }
        Ok(self.keys.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(n: u64) -> NonZeroU64 { NonZeroU64::new(n).unwrap() }

    #[test]
    fn native_roundtrip_and_atomic_limits() {
        let mut r = NativeRegistry::new(3, 16);
        let a = r.intern(&key(1)).unwrap();
        let b = r.intern(&key(u64::MAX)).unwrap();
        assert_ne!(a, b);
        assert_eq!(r.intern(&key(1)), Ok(a));
        assert_eq!(r.resolve_owned(b), Some(key(u64::MAX)));
        assert_eq!(r.intern(&key(2)), Err("identity budget"));
        assert_eq!(r.lookup(&key(2)), None);
        assert_eq!(r.memory_counts().0, 16);
        assert_eq!(r.validate(), Ok(2));
        r.limit = 2;
        assert_eq!(r.intern(&key(2)), Err("node capacity"));
        assert_eq!(r.resolve_owned(NodeId::from_index(2).unwrap()), None);
        assert_eq!(r.validate(), Ok(2));
    }

    #[test]
    fn native_detects_corrupt_mapping() {
        let mut r = NativeRegistry::new(2, 16);
        let a = r.intern(&key(1)).unwrap();
        r.intern(&key(2)).unwrap();
        r.by_key.insert(key(2), a);
        assert_eq!(r.validate(), Err("registry mapping"));
        r.by_key.remove(&key(2));
        assert_eq!(r.validate(), Err("registry cardinality"));
    }

    #[test]
    fn checked_index_boundaries() {
        assert_eq!(NodeId::from_index(0).unwrap().index(), 0);
        assert_eq!(NodeId::from_index(u32::MAX as usize).unwrap().index(), u32::MAX as usize);
        if let Some(overflow) = (u32::MAX as usize).checked_add(1) {
            assert_eq!(NodeId::from_index(overflow), Err("id capacity"));
        }
    }
}
