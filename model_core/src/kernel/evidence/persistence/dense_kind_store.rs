//! FN-UEGDI-044: one typed byte per graph-local node slot.
use super::node_kind::NodeKind;
use super::super::interning::NodeId;

#[derive(Default)]
pub(super) struct DenseKindStore {
    kinds: Vec<NodeKind>,
}

impl DenseKindStore {
    pub(super) fn get(&self, id: NodeId) -> Option<NodeKind> {
        self.kinds.get(id.index()).copied()
    }

    pub(super) fn len(&self) -> usize { self.kinds.len() }

    pub(super) fn capacity(&self) -> usize { self.kinds.capacity() }

    /// Reserve before mutating the graph. Failure leaves logical state intact.
    pub(super) fn reserve_next(&mut self) -> Result<(), &'static str> {
        self.kinds.try_reserve(1).map_err(|_| "allocation")
    }

    /// Caller must reserve first and register exactly one new graph slot.
    pub(super) fn push_reserved(&mut self, kind: NodeKind) {
        debug_assert!(self.kinds.len() < self.kinds.capacity());
        self.kinds.push(kind);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dense_kind_slots_are_typed_and_contiguous() {
        let mut store = DenseKindStore::default();
        for (i, kind) in [NodeKind::Book, NodeKind::Skill, NodeKind::Capability].into_iter().enumerate() {
            let id = NodeId::from_index(i).unwrap();
            assert_eq!(store.get(id), None);
            store.reserve_next().unwrap();
            store.push_reserved(kind);
            assert_eq!(store.get(id), Some(kind));
        }
        assert_eq!(store.len(), 3);
        assert!(store.capacity() >= 3);
        assert_eq!(store.get(NodeId::from_index(3).unwrap()), None);
    }
}
