//! OPT-07.G.4: explicit offline evaluation; never publishes a policy.
//! The caller must authorize the evaluation and supply a validated immutable graph.
use super::{csr_storage::CsrStorage, interning::NodeId, resource_ledger::ResourceLedger,
    micro_probe_resume::Route, SelectionPolicy, telemetry, validate_policy, versioned_policy_snapshot};
use std::sync::Arc;

#[derive(Debug)]
pub(super) struct Evaluation {
    pub base_version: u64,
    pub attempts: u64,
    pub sparse_fallbacks: u64,
    pub budget_denials: u64,
    pub candidate: SelectionPolicy,
}

// Count this evaluation's own outcomes, not differences of shared atomic counters.
// Both operations release their workspace before the next operation begins.
pub(super) fn evaluate(
    authorized: bool, graph: &CsrStorage, roots: &[NodeId], limit: usize,
    ledger: &Arc<ResourceLedger>,
) -> Result<Evaluation, &'static str> {
    if !authorized { return Err("evaluation not authorized"); }
    if roots.is_empty() || roots.len() > 1024 || limit == 0 {
        return Err("invalid evaluation bounds");
    }
    let (base_version, base) = versioned_policy_snapshot();
    let mut sparse_fallbacks = 0u64;
    let mut budget_denials = 0u64;
    let mut attempts = 0u64;
    for &root in roots {
        attempts += 1;
        match telemetry().affected(graph, root, limit, ledger, &base) {
            Ok(result) => { if result.route == Route::Sparse { sparse_fallbacks += 1; } }
            Err("workspace budget") => budget_denials += 1,
            Err(e) => return Err(e),
        }
        attempts += 1;
        match telemetry().impact_order(graph, root, limit, ledger) {
            Ok(_) => {}
            Err("workspace budget") => budget_denials += 1,
            Err(e) => return Err(e),
        }
    }
    let mut candidate = *base;
    // Experimental heuristic only: >=25% terminal denials tighten the dense byte
    // ceiling; otherwise >=25% sparse outcomes relax probe thresholds, never budgets.
    // Impact-order does not consume SelectionPolicy; aggregate denials are a signal,
    // not evidence that changing Affected policy will improve impact-order.
    if budget_denials * 4 >= attempts {
        candidate.max_dense_bytes = (candidate.max_dense_bytes / 2).max(1);
    } else if sparse_fallbacks * 4 >= attempts {
        candidate.min_discovered /= 2;
        candidate.min_scanned /= 2;
    }
    validate_policy(&candidate)?;
    Ok(Evaluation { base_version, attempts, sparse_fallbacks, budget_denials, candidate })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kernel::evidence::{update_policy, policy_snapshot, live_status_tests::TEST_POLICY};
    #[test]
    fn deputy_evaluation_contract() {
        let _guard = TEST_POLICY.lock().unwrap();
        let (version, old) = versioned_policy_snapshot();
        let n = 200003usize;
        let id = |i| NodeId::from_index(i).unwrap();
        let graph = CsrStorage::from_rows(n, 32, n*32,
            (0..n).map(|i| (i+1..if i<32 {i+2} else {i+1}).map(id))).unwrap();
        let ledger = ResourceLedger::new(4096);
        let before = telemetry().snapshot();
        assert!(evaluate(false, &graph, &[id(0)], 33, &ledger).is_err());
        assert_eq!(telemetry().snapshot(), before);
        let report = evaluate(true, &graph, &[id(0)], 33, &ledger).unwrap();
        assert_eq!((report.base_version, report.attempts, report.sparse_fallbacks, report.budget_denials),
            (version, 2, 1, 1));
        let after = telemetry().snapshot();
        assert_eq!(after.sparse_fallbacks, before.sparse_fallbacks + 1);
        assert_eq!(after.budget_denials, before.budget_denials + 1);
        assert_eq!(ledger.reserved(), 0);
        assert_eq!(versioned_policy_snapshot().0, version);
        assert!(Arc::ptr_eq(&old, &policy_snapshot()));
        assert_eq!(report.candidate.max_dense_bytes, (old.max_dense_bytes / 2).max(1));
        assert_eq!(update_policy(report.candidate), Ok(version + 1));
        assert_eq!(policy_snapshot().max_dense_bytes, report.candidate.max_dense_bytes);
        assert_eq!(update_policy(*old), Ok(version + 2));
        let settings = crate::json::Json::parse(&crate::deputy::settings_json(None)).unwrap();
        assert_eq!(settings.get("settings").unwrap().get_bool("automatic_learning"), Some(false));
    }
}
