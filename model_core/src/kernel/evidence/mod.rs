#[cfg(test)]
mod concurrency_stress_benchmark;
#[cfg(test)]
mod fresh_holdout_benchmark;
#[cfg(test)]
mod adaptive_impact_order;
#[cfg(test)]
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
#[cfg(test)]
mod resource_ledger;
#[cfg(test)]
mod workspace_accounting;
#[cfg(test)]
mod memory_accounting;
#[cfg(test)]
mod csr_memory_benchmark;
#[cfg(test)]
mod csr_benchmark;
#[cfg(test)]
mod csr_validation;
#[cfg(test)]
mod csr_dense_workspace;
#[cfg(test)]
mod csr_traversal;
#[cfg(test)]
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
