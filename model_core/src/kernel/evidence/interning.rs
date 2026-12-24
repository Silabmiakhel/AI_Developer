use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeId(u32);

impl NodeId {
    pub(super) fn from_index(index: usize) -> Result<Self, &'static str> {
        u32::try_from(index).map(Self).map_err(|_| "id capacity")
    }
    pub(super) fn index(self) -> usize { self.0 as usize }
}

pub struct IdentityRegistry {
    by_name: HashMap<Arc<str>, NodeId>,
    names: Vec<Arc<str>>,
    limit: usize,
    budget: usize,
    bytes: usize,
}

impl IdentityRegistry {
    pub fn new(limit: usize, budget: usize) -> Self {
        Self { by_name: HashMap::new(), names: Vec::new(), limit, budget, bytes: 0 }
    }
    pub(super) fn memory_counts(&self) -> (usize, usize, usize) {
        (self.bytes, self.names.capacity(), self.by_name.capacity())
    }

    /// Verify the bidirectional identity mapping and logical byte accounting.
    pub(super) fn validate(&self) -> Result<usize, &'static str> {
        if self.names.len() > self.limit { return Err("node capacity"); }
        if self.names.len() != self.by_name.len() { return Err("registry cardinality"); }
        let mut bytes = 0usize;
        for (index, name) in self.names.iter().enumerate() {
            if name.is_empty() || name.len() > 128 { return Err("invalid identity"); }
            let id = NodeId(u32::try_from(index).map_err(|_| "id capacity")?);
            if self.lookup(name.as_ref()) != Some(id) { return Err("registry mapping"); }
            bytes = bytes.checked_add(name.len()).ok_or("byte overflow")?;
        }
        if bytes != self.bytes { return Err("identity accounting"); }
        if bytes > self.budget { return Err("identity budget"); }
        Ok(self.names.len())
    }

    pub fn lookup(&self, name: &str) -> Option<NodeId> {
        self.by_name.get(name).copied()
    }
    pub fn resolve(&self, id: NodeId) -> Option<&str> {
        self.names.get(id.0 as usize).map(|s| s.as_ref())
    }
    pub fn intern(&mut self, name: &str) -> Result<NodeId, &'static str> {
        let key_bytes = <Self as super::registry_contract::RegistryContract>::key_bytes(name)?;
        if let Some(id) = self.lookup(name) { return Ok(id); }
        if self.names.len() >= self.limit { return Err("node capacity"); }
        let id = NodeId(u32::try_from(self.names.len()).map_err(|_| "id capacity")?);
        let bytes = self.bytes.checked_add(key_bytes).ok_or("byte overflow")?;
        if bytes > self.budget { return Err("identity budget"); }
        self.names.try_reserve(1).map_err(|_| "allocation")?;
        self.by_name.try_reserve(1).map_err(|_| "allocation")?;
        let name: Arc<str> = Arc::from(name);
        self.names.push(name.clone());
        self.by_name.insert(name, id);
        self.bytes = bytes;
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registry_validation_detects_inconsistency() {
        let mut r = IdentityRegistry::new(2, 8);
        assert_eq!(r.validate(), Ok(0));
        r.intern("a").unwrap();
        r.intern("bb").unwrap();
        assert_eq!(r.validate(), Ok(2));
        r.bytes += 1;
        assert_eq!(r.validate(), Err("identity accounting"));
        r.bytes -= 1;
        r.budget = 2;
        assert_eq!(r.validate(), Err("identity budget"));
        r.budget = 8;
        r.limit = 1;
        assert_eq!(r.validate(), Err("node capacity"));
        r.limit = 2;
        r.by_name.insert(Arc::from("a"), NodeId(1));
        assert_eq!(r.validate(), Err("registry mapping"));
        r.by_name.remove("a");
        assert_eq!(r.validate(), Err("registry cardinality"));
    }

    #[test]
    fn stable_roundtrip_and_limits() {
        let mut r = IdentityRegistry::new(2, 3);
        let a = r.intern("a").unwrap();
        assert_eq!(r.intern("a"), Ok(a));
        assert_eq!(r.intern("abc"), Err("identity budget"));
        assert_eq!(r.lookup("abc"), None);
        let b = r.intern("bb").unwrap();
        assert_ne!(a,b);
        assert_eq!(r.resolve(a), Some("a"));
        assert_eq!(r.resolve(b), Some("bb"));
        assert_eq!(r.intern("c"), Err("node capacity"));
        assert_eq!(r.resolve(NodeId(99)), None);
        assert_eq!(r.intern(""), Err("invalid identity"));
    }
}

// FN-UEGDI-038: adapt existing string registry without duplicating storage.
impl super::registry_contract::RegistryContract for IdentityRegistry {
    type Key = str;
    type OwnedKey = String;

    fn new(limit: usize, budget: usize) -> Self { IdentityRegistry::new(limit, budget) }
    fn lookup(&self, key: &str) -> Option<NodeId> { IdentityRegistry::lookup(self, key) }
    fn resolve_owned(&self, id: NodeId) -> Option<String> { self.resolve(id).map(str::to_owned) }
    fn key_bytes(key: &str) -> Result<usize, &'static str> {
        if key.is_empty() || key.len() > 128 { return Err("invalid identity"); }
        Ok(key.len())
    }
    fn intern(&mut self, key: &str) -> Result<NodeId, &'static str> { IdentityRegistry::intern(self, key) }
    fn memory_counts(&self) -> (usize, usize, usize) { IdentityRegistry::memory_counts(self) }
    fn validate(&self) -> Result<usize, &'static str> { IdentityRegistry::validate(self) }
}
