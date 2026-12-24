# UEGDI 2.2.1 — Typed evidence identity
Status: completed for identity implementation and non-MySQL regression scope.

## Contract
BLAKE2b-512, domain madar-evidence-v1, three UTF-8 fields in book/chunk/body order, each prefixed by its byte length as big-endian u64. No Unicode normalization. Binary identity is 64 bytes; canonical lowercase hex is 128 ASCII bytes. Decoder rejects uppercase, invalid characters and incorrect length. Identity is not proof of evidence truth. Process-local graph NodeId is a distinct concept.

## Registry
- TECH-UEGDI-DB-002: fixed Rust byte arrays and existing blake2 0.10 dependency; no new dependency. Reference: https://www.rfc-editor.org/rfc/rfc7693 (reference link, not independently retrieved in this documentation step).
- FN-UEGDI-024: digest.rs binary digest.
- FN-UEGDI-025/026: codec.rs encode/decode.
- FN-UEGDI-027: identity/mod.rs typed EvidenceIdentity interface.
- TEST-UEGDI-023: identity/tests.rs legacy compatibility, all byte values, invalid hex, field boundaries.
- BENCH-UEGDI-024: src/bin/bench_evidence_identity.rs.
- Production wrapper in evidence/mod.rs preserves existing string API; legacy implementation retained in tests and benchmark only.

## Change ledger
b5ac511 digest; b95d59e codec; d47d76e typed interface; 6e181f7 tests; 41090cd test registration; b603395 test-only integration; 6bbf781 production integration; 1f771e9 benchmark.

## Validation (user-reported Windows GNU release)
Four targeted tests passed, zero failures, 0.01s, exit 0. Subsequent evidence suite exit 0 reported, exact test count not supplied. All-target check completed in 3.54s with 17 dead-code warnings (14 baseline, 3 identity-related). Future persistence methods retained. Benchmark compiled and ran with exit 0.

```csv
body_bytes,mode,p50_ns_per_op,p95_ns_per_op,output_bytes
128,legacy_hex,861.88,1494.70,128
128,typed_hex,758.79,1124.04,128
128,binary,532.75,941.20,64
1024,legacy_hex,2013.24,3475.76,128
1024,typed_hex,1976.25,2887.83,128
1024,binary,1752.98,2888.23,64
8192,legacy_hex,12515.72,18336.43,128
8192,typed_hex,12436.04,17920.70,128
8192,binary,12228.12,14199.61,64
65536,legacy_hex,97290.62,166243.75,128
65536,typed_hex,96315.62,160004.69,128
65536,binary,96461.72,165339.84,64
```

One warm-up round, 21 measured batch averages per mode, rotating order; P50/P95 are quantiles of batch averages, not individual request latencies. One reported run, no statistical confidence interval. Binary raw payload is 50% smaller, not a measured total RAM or database reduction. No MySQL schema changes or database performance claims. Future admin benchmark visibility and persistence integration remain pending. Final all-target regression recorded below.

## Final regression closure — 2026-12-24
User-reported locked Windows GNU all-target check: 1.10s, exit 0, 17 dead-code warnings. Release compilation 2.35s. All-target tests: library 7, evidence graph 5, evidence identity 4, fast A&Q 1, graph compare 21, Moka 2, main 52; total 92 successful executions, zero failures, one MySQL integration test filtered, exit 0. Sum of suite times 2.28s, not wall time. Identity tests run in both main and benchmark targets; execution count is not unique test count. Four zero-test targets compiled. Identity implementation stage closed; database persistence, admin integration and database validation remain pending. No database changes performed.
