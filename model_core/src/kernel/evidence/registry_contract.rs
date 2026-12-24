//! FN-UEGDI-037: identity storage contract for the shared graph engine.
use super::interning::NodeId;

/// Implementations must maintain a bijection between keys and dense,
/// snapshot-local NodeIds. Existing IDs must never change.
/// Byte accounting describes logical identity payload, not allocator usage.
pub(super) trait RegistryContract {
    type Key: ?Sized;
    type OwnedKey: Eq + std::hash::Hash;

    fn new(limit: usize, budget: usize) -> Self where Self: Sized;
    fn lookup(&self, key: &Self::Key) -> Option<NodeId>;
    fn resolve_owned(&self, id: NodeId) -> Option<Self::OwnedKey>;
    /// Validate key and return its logical payload size.
    fn key_bytes(key: &Self::Key) -> Result<usize, &'static str>;
    /// Duplicate keys return their existing ID. Failure must not change
    /// logical contents or accounting (allocated capacity may change).
    fn intern(&mut self, key: &Self::Key) -> Result<NodeId, &'static str>;
    /// Return logical identity bytes, reverse-vector capacity, map capacity.
    fn memory_counts(&self) -> (usize, usize, usize);
    /// Verify mapping, dense ID range, limits and accounting.
    fn validate(&self) -> Result<usize, &'static str>;
}
