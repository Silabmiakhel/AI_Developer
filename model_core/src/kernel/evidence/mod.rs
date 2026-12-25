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
use std::sync::{Arc, LazyLock};
use execution_telemetry::ExecutionTelemetry;
use micro_probe_resume::SelectionPolicy;

static TELEMETRY: ExecutionTelemetry = ExecutionTelemetry::new();
static POLICY: LazyLock<ArcSwap<SelectionPolicy>> =
    LazyLock::new(|| ArcSwap::from_pointee(SelectionPolicy::default()));

fn telemetry() -> &'static ExecutionTelemetry { &TELEMETRY }
fn policy_snapshot() -> Arc<SelectionPolicy> { POLICY.load_full() }

pub fn status_json() -> String {
    let t = telemetry().snapshot();
    let p = policy_snapshot();
    format!(
        concat!(
            "{{\"live_routing\":false,\"leaf_hits\":{},\"stack_hits\":{},",
            "\"dense_resumes\":{},\"sparse_fallbacks\":{},\"budget_denials\":{},",
            "\"policy\":{{\"max_dense_bytes\":{},\"max_dense_nodes\":{},",
            "\"min_discovered\":{},\"min_scanned\":{}}}}}"
        ),
        t.leaf_hits, t.stack_hits, t.dense_resumes, t.sparse_fallbacks,
        t.budget_denials, p.max_dense_bytes, p.max_dense_nodes,
        p.min_discovered, p.min_scanned
    )
}

#[cfg(test)]
mod live_status_tests {
    use super::*;
    #[test]
    fn evidence_status_wiring() {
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
