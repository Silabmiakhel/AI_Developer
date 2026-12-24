# ARCH-UCEC-001 — Unified Cognitive Execution Core
Approved architecture; implementation phase 1 only.
Purpose: coordinate independent engines through typed contracts, resource-aware planning and mandatory evidence validation. Existing ARCH-038 Resource Governor, ARCH-051 Capability Registry, ARCH-033 Cascade, ARCH-049 deputy and ARCH-070 data movement remain authoritative; detailed mapping pending.
## ALG-UCEC-001 / FN-UCEC-001 planner::plan
Input RequestPolicy (grounded, external_evidence, candidate_enabled); output Route Reject/Grounded/ReviewedCandidate. Reject ungrounded or caller-provided sources/context before retrieval. Otherwise select candidate lookup if enabled; existing retrieval and independent output verifier remain mandatory. O(1) time/space; no allocation or locks. Candidate route is an attempt, not a hit. Test all eight Boolean combinations. This changes direct chat API behavior to HTTP 400 for previously accepted but ultimately rejected requests.
## FN-UCEC-002 kernel::select
Wrap planner and increment relaxed atomic counters. O(1), no request content stored. Counters approximate concurrent observations, reset at restart, not durable audit.
## Interfaces
GET /kernel/status; Deputy General Settings read-only telemetry. No new dependencies.
## Future design
Cost minimization over feasible evidence-valid plans, normalized latency/RAM/CPU/GPU costs; calibrated estimates and quality gates required before enabling adaptive routing. L0-L6 routes, skill execution, scheduling, cancellation, capability resolution, durable traces and deputy integration not implemented. Preserve existing architecture; do not create parallel engines.
## Validation
cargo test --release --target x86_64-pc-windows-gnu --bin madar-model-core kernel::planner::tests
Compile and integration tests pending. Benchmark against same hardware and dataset; no measured speed claim.
Sources: https://doc.rust-lang.org/std/sync/atomic/enum.Ordering.html ; https://doc.rust-lang.org/book/ch10-02-traits.html
