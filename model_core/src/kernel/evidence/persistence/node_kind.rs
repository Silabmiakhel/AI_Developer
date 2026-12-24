//! FN-UEGDI-028: stable node kind wire identifiers.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NodeKind {
    Book = 1,
    Chunk = 2,
    Evidence = 3,
    Claim = 4,
    Experience = 5,
    Skill = 6,
    Capability = 7,
}

impl NodeKind {
    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Book),
            2 => Some(Self::Chunk),
            3 => Some(Self::Evidence),
            4 => Some(Self::Claim),
            5 => Some(Self::Experience),
            6 => Some(Self::Skill),
            7 => Some(Self::Capability),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_codes_and_unknown_rejection() {
        let kinds = [
            NodeKind::Book, NodeKind::Chunk, NodeKind::Evidence,
            NodeKind::Claim, NodeKind::Experience, NodeKind::Skill,
            NodeKind::Capability,
        ];
        for (index, kind) in kinds.into_iter().enumerate() {
            assert_eq!(kind.code(), (index + 1) as u8);
            assert_eq!(NodeKind::from_code(kind.code()), Some(kind));
        }
        for code in 0..=u8::MAX {
            assert_eq!(NodeKind::from_code(code).is_some(), (1..=7).contains(&code));
        }
        assert_eq!(std::mem::size_of::<NodeKind>(), 1);
    }
}
