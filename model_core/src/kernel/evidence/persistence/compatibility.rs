//! FN-UEGDI-033: constant-time endpoint policy; not an authorization or evidence gate.
use super::{node_kind::NodeKind, relation_kind::RelationKind};

pub const fn allows(source: NodeKind, target: NodeKind, relation: RelationKind) -> bool {
    use NodeKind::*;
    match relation {
        RelationKind::DerivedFrom => matches!((source, target),
            (Book, Chunk) | (Chunk, Evidence) | (Evidence, Claim) |
            (Evidence, Experience) | (Claim, Experience) | (Experience, Skill)),
        RelationKind::Requires => matches!((source, target),
            (Capability, Capability) | (Capability, Skill) | (Skill, Skill)),
        RelationKind::RelatedTo => true,
        RelationKind::Supports | RelationKind::Contradicts => matches!((source, target),
            (Evidence, Claim) | (Claim, Claim)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhaustive_policy_matrix() {
        // Bit masks indexed by relation and source code; bit zero is target code 1.
        let expected: [[u8; 7]; 5] = [
            [2, 4, 24, 16, 32, 0, 0],
            [0, 0, 0, 0, 0, 32, 96],
            [127; 7],
            [0, 0, 8, 8, 0, 0, 0],
            [0, 0, 8, 8, 0, 0, 0],
        ];
        for r in 1..=5 {
            for s in 1..=7 {
                for t in 1..=7 {
                    assert_eq!(
                        allows(NodeKind::from_code(s).unwrap(), NodeKind::from_code(t).unwrap(),
                            RelationKind::from_code(r).unwrap()),
                        expected[(r-1) as usize][(s-1) as usize] & (1 << (t-1)) != 0
                    );
                }
            }
        }
    }
}
