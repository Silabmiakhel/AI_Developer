# ARCH-UEGDI-001 — Phase 2.1 MySQL baseline audit
Date: 2026-12-24
Parent: [Graph engine](ARCH-UEGDI-001-GRAPH.md)
Status: baseline audit complete on supplied observations; schema design pending.
Baseline commit db5d8c2: Cargo.lock synchronized, locked all-target check exit 0, 0.30s, 14 known dead-code warnings, clean working tree.

## AUD-UEGDI-DB-001 — Runtime baseline
User-reported MySQL 8.0.46, Windows MySQL80 running, database madar. 24 InnoDB tables, utf8mb4_0900_ai_ci. Buffer pool 134217728 bytes, page 16384 bytes, packet 67108864 bytes, max connections 151, REPEATABLE-READ. No tuning performed.
10 Django system tables, 8 Rust KB tables, 6 legacy main tables. Rust mysql.rs defines four additional tables absent in observed database: fast_aq_entries, fast_aq_vectors, fast_aq_duplicate_keys, benchmark_runs. Cause not established.
KB estimated rows: books 1, chapters 2, chunks 2, indexes 1, logs 34, sections 0, settings 15, vectors 2. Estimates not exact counts.
14 KB BTREE indexes (8 primary, 6 secondary). Six confirmed KB foreign keys: chapters/books, chunks/books, indexes/books, sections/chapters, vectors/chunks ON DELETE CASCADE; processing_logs/books SET NULL. All six UPDATE NO ACTION. Initial KEY_COLUMN_USAGE output omitted chapter FK; SHOW CREATE TABLE and REFERENTIAL_CONSTRAINTS confirmed it exists. Orphan chapters 0. No repair required.
Exact legacy counts: main_resource 0, main_knowledgechunk 0, main_knowledgebasesettings 1, main_knowledgelog 0, main_knowledgepack 0, main_answerrecord 0. Preserve settings and all original books. Counts are point-in-time observations, not deletion authorization.

## Software dependency audit
AUD-UEGDI-001: main/views.py api_kb_resource_update uses legacy Resource and Python FTS/rebuild/invalidation. Rust-only book without matching legacy record returns 404 by code inspection.
AUD-UEGDI-002: api_chat writes legacy AnswerRecord; Fast A&Q draft from log_id reads it.
AUD-UEGDI-003: api_kb_packs reads/writes KnowledgePack and validates against legacy Resource.
AUD-UEGDI-004: index context and resource/log endpoints read legacy settings, answers, packs, logs and stale counts. templates/index.html consumes these values.
main/apps.py calls kb.ensure_resource_dirs; main/admin.py registers legacy models; main/tests.py tests legacy processing; doc/kb-calibration.py and doc/kb-defaults-experiment.py use Python processing. Historical migrations must remain valid. Static grep is not exhaustive dynamic dependency analysis. Findings from user grep and direct views.py inspection, not live reproduction.

## Proposed migration sequence
Phase 2 persistent graph; phase 3 versioning/invalidation; phase 4 answer and pack integration; phase 5 deputy/memory; phase 6 UI/API controls; phase 7 verified legacy cleanup. No deletion before replacement, dependency verification and data preservation. Rust owns processing, Django UI/auth/admin. Preserve original books and historical experiment evidence. Binary identity comparison to be evaluated in schema design, not yet selected. Cascade behavior must not silently erase provenance or bypass invalidation.

## Technology registry / references
TECH-UEGDI-DB-001 MySQL 8.0 InnoDB and existing Rust mysql crate; reuse existing connection pool subject to design review.
https://dev.mysql.com/doc/refman/8.0/en/innodb-storage-engine.html
https://dev.mysql.com/doc/refman/8.0/en/innodb-transaction-isolation-levels.html
https://dev.mysql.com/doc/refman/8.0/en/create-table-foreign-keys.html
https://dev.mysql.com/doc/refman/8.0/en/information-schema-tables-table.html
Official reference links recorded, not independently fetched in this audit. No new algorithm, dependency, setting, migration or production code introduced. No database writes performed by audit. MySQL integration test remains deferred to isolated database. Next gate: verify documentation receipt before phase 2.2 schema design.
