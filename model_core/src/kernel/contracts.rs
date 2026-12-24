#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route { Reject, Grounded, ReviewedCandidate }
pub struct RequestPolicy { pub grounded: bool, pub external_evidence: bool, pub candidate_enabled: bool }
