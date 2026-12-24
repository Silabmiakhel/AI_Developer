//! FN-UEGDI-032: structural edge validation before graph or database access.
use super::{node_id::PersistentNodeId, relation_kind::RelationKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeError {
    SelfLoop,
}

impl EdgeError {
    pub const fn code(self) -> &'static str {
        match self {
            Self::SelfLoop => "GRAPH_EDGE_SELF_LOOP",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GraphEdge {
    source: PersistentNodeId,
    target: PersistentNodeId,
    kind: RelationKind,
}

impl GraphEdge {
    pub fn new(source: PersistentNodeId, target: PersistentNodeId, kind: RelationKind) -> Result<Self, EdgeError> {
        if source == target {
            return Err(EdgeError::SelfLoop);
        }
        Ok(Self { source, target, kind })
    }

    pub const fn source(&self) -> PersistentNodeId { self.source }
    pub const fn target(&self) -> PersistentNodeId { self.target }
    pub const fn kind(&self) -> RelationKind { self.kind }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_self_loops_for_all_relation_kinds() {
        let id = PersistentNodeId::new(1).unwrap();
        for code in 1..=5 {
            let kind = RelationKind::from_code(code).unwrap();
            let error = GraphEdge::new(id, id, kind).unwrap_err();
            assert_eq!(error, EdgeError::SelfLoop);
            assert_eq!(error.code(), "GRAPH_EDGE_SELF_LOOP");
        }
    }

    #[test]
    fn preserves_direction_and_relation_kind() {
        let a = PersistentNodeId::new(1).unwrap();
        let b = PersistentNodeId::new(u64::MAX).unwrap();
        for code in 1..=5 {
            let kind = RelationKind::from_code(code).unwrap();
            let edge = GraphEdge::new(a, b, kind).unwrap();
            assert_eq!(edge.source(), a);
            assert_eq!(edge.target(), b);
            assert_eq!(edge.kind(), kind);
            assert_ne!(edge, GraphEdge::new(b, a, kind).unwrap());
        }
    }
}
