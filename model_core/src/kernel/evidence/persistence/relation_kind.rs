//! FN-UEGDI-031: stable relationship codes and computational classification.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RelationKind {
    /// Stored direction: prerequisite -> derived dependent.
    DerivedFrom = 1,
    /// Stored direction: requirement -> requiring dependent.
    Requires = 2,
    RelatedTo = 3,
    Supports = 4,
    Contradicts = 5,
}

impl RelationKind {
    pub const fn code(self) -> u8 {
        self as u8
    }

    pub const fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::DerivedFrom),
            2 => Some(Self::Requires),
            3 => Some(Self::RelatedTo),
            4 => Some(Self::Supports),
            5 => Some(Self::Contradicts),
            _ => None,
        }
    }

    pub const fn is_computational(self) -> bool {
        matches!(self, Self::DerivedFrom | Self::Requires)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_codes_and_unknown_rejection() {
        let kinds = [RelationKind::DerivedFrom, RelationKind::Requires,
            RelationKind::RelatedTo, RelationKind::Supports, RelationKind::Contradicts];
        for (index, kind) in kinds.into_iter().enumerate() {
            assert_eq!(kind.code(), (index + 1) as u8);
            assert_eq!(RelationKind::from_code(kind.code()), Some(kind));
        }
        for code in 0..=u8::MAX {
            assert_eq!(RelationKind::from_code(code).is_some(), (1..=5).contains(&code));
        }
        assert_eq!(std::mem::size_of::<RelationKind>(), 1);
    }

    #[test]
    fn only_dependencies_enter_computational_graph() {
        for code in 1..=5 {
            assert_eq!(RelationKind::from_code(code).unwrap().is_computational(), code <= 2);
        }
    }
}
