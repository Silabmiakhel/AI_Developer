pub(crate) mod skill_composition;
pub(crate) mod skill_synthesis;
pub(crate) mod experience_distillation;
pub(crate) mod typed_synthesis;
pub(crate) mod live_snapshot;
mod deputy_evaluation;
mod execution_telemetry;
#[cfg(test)]
mod concurrency_stress_benchmark;
#[cfg(test)]
mod fresh_holdout_benchmark;
mod adaptive_impact_order;
mod micro_probe_resume;
#[cfg(test)]
mod independent_calibration_benchmark;
#[cfg(test)]
mod offline_calibration;
#[cfg(test)]
mod selection_evaluation;
#[cfg(test)]
mod calibrated_selector;
#[cfg(test)]
mod calibration_domain;
#[cfg(test)]
mod residual_calibration;
#[cfg(test)]
mod calibration_benchmark;
#[cfg(test)]
mod execution_admission;
#[cfg(test)]
mod execution_selector;
#[cfg(test)]
mod execution_cost;
#[cfg(test)]
mod graph_features;
#[cfg(test)]
mod generation_benchmark;
#[cfg(test)]
mod resource_benchmark;
#[cfg(test)]
mod resource_validation;
#[cfg(test)]
mod generation_accounting;
mod resource_ledger;
mod workspace_accounting;
#[cfg(test)]
mod memory_accounting;
#[cfg(test)]
mod csr_memory_benchmark;
#[cfg(test)]
mod csr_benchmark;
#[cfg(test)]
mod csr_validation;
mod csr_dense_workspace;
#[cfg(test)]
mod csr_traversal;
mod csr_storage;
#[cfg(test)]
mod native_registry;
mod registry_contract;
// Persistence contracts remain test-only until database integration.
#[cfg(test)]
mod persistence;
pub mod identity;
pub mod numeric_graph;
pub mod interning;
// Reference implementation for regression tests; standalone benchmarks import it directly.
#[cfg(test)]
mod graph;
pub fn identity(book: &str, chunk: &str, body: &str) -> String {
    identity::EvidenceIdentity::derive(book, chunk, body).to_hex()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn identity_changes_with_dependency() {
        let a=identity("a","b","متن");
        assert_eq!(a,identity("a","b","متن"));
        assert_ne!(a,identity("a","b","متن جدید"));
        assert_ne!(a,identity("a","c","متن"));
        assert_ne!(identity("ab","c","d"),identity("a","bc","d"));
    }
}

// OPT-07.G.2: process-wide observation and immutable policy snapshots.
use arc_swap::ArcSwap;
use std::sync::{Arc, LazyLock, atomic::{AtomicU64, Ordering}};
use execution_telemetry::ExecutionTelemetry;
pub use micro_probe_resume::SelectionPolicy;

static TELEMETRY: ExecutionTelemetry = ExecutionTelemetry::new();
static POLICY: LazyLock<ArcSwap<SelectionPolicy>> =
    LazyLock::new(|| ArcSwap::from_pointee(SelectionPolicy::default()));

// High bit reserves the publication slot; competing writers fail rather than block.
static POLICY_VERSION: AtomicU64 = AtomicU64::new(1);
const PUBLISHING: u64 = 1 << 63;

/// Internal governance boundary: callers must obtain approval and validate KB evidence
/// before invoking this hook. This function validates structural policy bounds only.
/// No automatic Deputy learning or production routing is enabled.
pub fn update_policy(next: SelectionPolicy) -> Result<u64, &'static str> {
    validate_policy(&next)?;
    let current = POLICY_VERSION.load(Ordering::Acquire);
    if current & PUBLISHING != 0 { return Err("policy publication busy"); }
    if current == PUBLISHING - 1 { return Err("policy version exhausted"); }
    let next = Arc::new(next);
    POLICY_VERSION.compare_exchange(current, current | PUBLISHING,
        Ordering::AcqRel, Ordering::Acquire).map_err(|_| "policy publication busy")?;
    POLICY.store(next);
    let version = current + 1;
    POLICY_VERSION.store(version, Ordering::Release);
    Ok(version)
}

fn validate_policy(next: &SelectionPolicy) -> Result<(), &'static str> {
    if next.max_dense_bytes == 0 || next.max_dense_nodes == 0 {
        return Err("zero policy ceiling");
    }
    if next.min_discovered > 32 || next.min_scanned > 128
        || next.min_discovered > next.max_dense_nodes {
        return Err("invalid probe threshold");
    }
    Ok(())
}

fn versioned_policy_snapshot() -> (u64, Arc<SelectionPolicy>) {
    loop {
        let before = POLICY_VERSION.load(Ordering::Acquire);
        if before & PUBLISHING != 0 { std::thread::yield_now(); continue; }
        let policy = policy_snapshot();
        let after = POLICY_VERSION.load(Ordering::Acquire);
        if before == after { return (before, policy); }
    }
}

fn telemetry() -> &'static ExecutionTelemetry { &TELEMETRY }
fn policy_snapshot() -> Arc<SelectionPolicy> { POLICY.load_full() }

pub fn status_json() -> String {
    let t = telemetry().snapshot();
    let (version, p) = versioned_policy_snapshot();
    let (ready, generation, nodes, edges) = live_snapshot::status();
    format!(
        concat!(
            "{{\"live_routing\":false,\"snapshot_ready\":{},\"snapshot_generation\":{},\"snapshot_nodes\":{},\"snapshot_edges\":{},\"policy_version\":{},\"leaf_hits\":{},\"stack_hits\":{},",
            "\"dense_resumes\":{},\"sparse_fallbacks\":{},\"budget_denials\":{},",
            "\"policy\":{{\"max_dense_bytes\":{},\"max_dense_nodes\":{},",
            "\"min_discovered\":{},\"min_scanned\":{}}}}}"
        ),
        ready, generation, nodes, edges, version, t.leaf_hits, t.stack_hits, t.dense_resumes, t.sparse_fallbacks,
        t.budget_denials, p.max_dense_bytes, p.max_dense_nodes,
        p.min_discovered, p.min_scanned
    )
}

#[cfg(test)]
mod live_status_tests {
    use super::*;
    // Serialize tests that inspect or mutate the process-global policy.
    pub(super) static TEST_POLICY: std::sync::Mutex<()> = std::sync::Mutex::new(());
    #[test]
    fn evidence_status_wiring() {
        let _guard = TEST_POLICY.lock().unwrap();
        let status = crate::kernel::status_json();
        let evidence = status_json();
        assert!(status.ends_with(&format!(",\"evidence\":{}}}", evidence)));
        assert!(evidence.contains("\"live_routing\":false"));
        let t = telemetry().snapshot();
        for (key, value) in [
            ("leaf_hits", t.leaf_hits), ("stack_hits", t.stack_hits),
            ("dense_resumes", t.dense_resumes), ("sparse_fallbacks", t.sparse_fallbacks),
            ("budget_denials", t.budget_denials),
        ] {
            assert!(evidence.contains(&format!("\"{}\":{}", key, value)));
        }
        let p = policy_snapshot();
        assert!(evidence.contains(&format!("\"max_dense_bytes\":{}", p.max_dense_bytes)));
        assert!(Arc::ptr_eq(&p, &policy_snapshot()));
        assert!(std::ptr::eq(telemetry(), telemetry()));
    }
}

#[cfg(test)]
mod governed_policy_tests {
    use super::*;
    #[test]
    fn governed_publication_contract() {
        let _guard = super::live_status_tests::TEST_POLICY.lock().unwrap();
        let (version, old) = versioned_policy_snapshot();
        let invalid = SelectionPolicy { max_dense_bytes: 0, ..*old };
        assert!(update_policy(invalid).is_err());
        assert!(update_policy(SelectionPolicy { min_scanned: 129, ..*old }).is_err());
        assert_eq!(versioned_policy_snapshot().0, version);
        assert!(Arc::ptr_eq(&old, &policy_snapshot()));
        let next = SelectionPolicy { max_dense_bytes: 4096, max_dense_nodes: 128,
            min_discovered: 8, min_scanned: 16 };
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..200 {
                        let (v, p) = versioned_policy_snapshot();
                        if v == version { assert!(Arc::ptr_eq(&old, &p)); }
                        else {
                            assert_eq!(v, version + 1);
                            assert_eq!((p.max_dense_bytes, p.max_dense_nodes, p.min_discovered, p.min_scanned),
                                (4096, 128, 8, 16));
                        }
                    }
                });
            }
            assert_eq!(update_policy(next), Ok(version + 1));
        });
        let status = crate::json::Json::parse(&status_json()).unwrap();
        assert_eq!(status.get_u64("policy_version"), Some(version + 1));
        assert_eq!(status.get("policy").unwrap().get_u64("max_dense_bytes"), Some(4096));
        assert_eq!(update_policy(*old), Ok(version + 2));
    }
}
