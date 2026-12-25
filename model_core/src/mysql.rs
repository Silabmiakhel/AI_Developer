//! MySQL metadata store for the MADAR Knowledge Base vectorization layer.
//!
//! MySQL is the canonical store (books, chunks, vectors, indexes, settings, logs);
//! FAISS (see src/faiss.rs) provides fast similarity search over the vectors.
//! All access is synchronous and lives in Rust.

use mysql::prelude::*;
use mysql::{Pool, Row};

const DB_USER: &str = "root";
const DB_HOST: &str = "127.0.0.1";
const DB_PORT: u16 = 3306;
const DB_NAME: &str = "madar";

/// Percent-encode userinfo for a mysql:// URL (e.g. `@` in a password -> `%40`).
fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// Read MySQL connection settings from environment variables.
///
/// Required: `MADAR_DB_PASSWORD` (no hardcoded secret anywhere in the project).
/// Optional: `MADAR_DB_USER` (default root), `MADAR_DB_HOST` (default 127.0.0.1),
/// `MADAR_DB_PORT` (default 3306), `MADAR_DB_NAME` (default madar).
pub fn db_config_from_env() -> Result<String, String> {
    let pass = std::env::var("MADAR_DB_PASSWORD").map_err(|_| {
        "MADAR_DB_PASSWORD environment variable is required (set it before starting Madar)".to_string()
    })?;
    if pass.is_empty() {
        return Err("MADAR_DB_PASSWORD environment variable must not be empty".to_string());
    }
    let user = std::env::var("MADAR_DB_USER").unwrap_or_else(|_| DB_USER.to_string());
    let host = std::env::var("MADAR_DB_HOST").unwrap_or_else(|_| DB_HOST.to_string());
    let port = std::env::var("MADAR_DB_PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(DB_PORT);
    let name = std::env::var("MADAR_DB_NAME").unwrap_or_else(|_| DB_NAME.to_string());
    Ok(format!(
        "mysql://{}:{}@{}:{}/{}",
        url_encode(&user),
        url_encode(&pass),
        host,
        port,
        url_encode(&name)
    ))
}

pub const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS model_registry (
 version_tag VARCHAR(32) CHARACTER SET ascii COLLATE ascii_bin PRIMARY KEY,
 track ENUM('weekly_books','nightly_experience') NOT NULL,
 base_model VARCHAR(191) NOT NULL,
 parent_version_tag VARCHAR(32) CHARACTER SET ascii COLLATE ascii_bin NULL,
 weights_path VARCHAR(1000) NOT NULL, gguf_path VARCHAR(1000) NOT NULL,
 dataset_digest CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 sample_count BIGINT UNSIGNED NOT NULL, lang_mix_json JSON NOT NULL,
 weights_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
 gguf_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
 weights_bytes BIGINT UNSIGNED NULL, gguf_bytes BIGINT UNSIGNED NULL,
 eval_score_ppm INT UNSIGNED NULL, reasoning_score_ppm INT UNSIGNED NULL,
 eval_fa_ppm INT UNSIGNED NULL, eval_en_ppm INT UNSIGNED NULL, eval_ar_ppm INT UNSIGNED NULL,
 reasoning_fa_ppm INT UNSIGNED NULL, reasoning_en_ppm INT UNSIGNED NULL, reasoning_ar_ppm INT UNSIGNED NULL,
 evaluator_id VARCHAR(191) NULL, eval_set_digest CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL,
 heartbeat_at TIMESTAMP(6) NULL, failure_reason VARCHAR(500) NULL,
 status ENUM('training','evaluating','active','rolled_back','rejected') NOT NULL DEFAULT 'training',
 created_at TIMESTAMP(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6), activated_at TIMESTAMP(6) NULL,
 active_slot TINYINT GENERATED ALWAYS AS (CASE WHEN status='active' AND track='weekly_books' THEN 1 WHEN status='active' AND track='nightly_experience' THEN 2 ELSE NULL END) STORED,
 UNIQUE KEY uq_model_registry_active(active_slot),
 FOREIGN KEY (parent_version_tag) REFERENCES model_registry(version_tag)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
CREATE TABLE IF NOT EXISTS model_registry_gate (
 id TINYINT PRIMARY KEY
) ENGINE=InnoDB;
INSERT IGNORE INTO model_registry_gate(id) VALUES (1);

CREATE TABLE IF NOT EXISTS deputy_teacher_calibrations (
 teacher_model VARCHAR(191) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
 teacher_version VARCHAR(128) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
 distilled_count BIGINT UNSIGNED NOT NULL, contested_count BIGINT UNSIGNED NOT NULL,
 unsupported_count BIGINT UNSIGNED NOT NULL, reliability_ppm INT UNSIGNED NOT NULL,
 updated_at TIMESTAMP(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6) ON UPDATE CURRENT_TIMESTAMP(6),
 PRIMARY KEY (teacher_model,teacher_version), INDEX idx_deputy_reliability (reliability_ppm,teacher_model,teacher_version)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
CREATE TABLE IF NOT EXISTS deputy_distilled_experiences (
 experience_id CHAR(128) CHARACTER SET ascii COLLATE ascii_bin PRIMARY KEY,
 target_claim CHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 derivation_digest CHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 verdict VARCHAR(32) NOT NULL, confidence_ppm INT UNSIGNED NOT NULL,
 depth INT UNSIGNED NOT NULL, min_supporting_books INT UNSIGNED NOT NULL,
 root_evidence INT UNSIGNED NOT NULL, contested_ancestors INT UNSIGNED NOT NULL,
 teacher_model VARCHAR(512) COLLATE utf8mb4_bin NOT NULL, teacher_version VARCHAR(256) COLLATE utf8mb4_bin NOT NULL,
 trace_id VARCHAR(256) NOT NULL, created_at TIMESTAMP(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
 INDEX idx_deputy_experience_claim (target_claim,verdict),
 INDEX idx_deputy_experience_teacher (teacher_model(191),teacher_version(128),verdict)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
CREATE TABLE IF NOT EXISTS deputy_distilled_skills (
 skill_id CHAR(128) CHARACTER SET ascii COLLATE ascii_bin PRIMARY KEY,
 target_claim CHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 required_premises_json MEDIUMTEXT NOT NULL, supporting_experiences_json MEDIUMTEXT NOT NULL,
 skill_confidence_ppm INT UNSIGNED NOT NULL, min_supporting_books INT UNSIGNED NOT NULL,
 depth INT UNSIGNED NOT NULL, active TINYINT(1) NOT NULL DEFAULT 0,
 created_at TIMESTAMP(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
 INDEX idx_deputy_skill_active (active,skill_confidence_ppm,skill_id), INDEX idx_deputy_skill_claim (target_claim,active)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
CREATE TABLE IF NOT EXISTS deputy_skill_source_books (
 book_id VARCHAR(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
 skill_id CHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 PRIMARY KEY (book_id,skill_id), INDEX idx_deputy_skill_book_skill (skill_id),
 CONSTRAINT fk_deputy_skill_book_skill FOREIGN KEY (skill_id) REFERENCES deputy_distilled_skills(skill_id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
CREATE TABLE IF NOT EXISTS deputy_skill_audit_events (
 event_id BIGINT UNSIGNED AUTO_INCREMENT PRIMARY KEY,
 skill_id CHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 event_type VARCHAR(40) NOT NULL, prev_state VARCHAR(32), next_state VARCHAR(32) NOT NULL,
 prev_confidence_ppm INT UNSIGNED, next_confidence_ppm INT UNSIGNED NOT NULL,
 reason VARCHAR(255) NOT NULL, created_at TIMESTAMP(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
 INDEX idx_skill_audit (skill_id,created_at,event_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
CREATE TABLE IF NOT EXISTS deputy_skill_source_chunks (
 book_id VARCHAR(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,
 chunk_id CHAR(36) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 chunk_sha256 CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 skill_id CHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 PRIMARY KEY (book_id,chunk_id,skill_id), INDEX idx_chunk_skill (skill_id,book_id),
 CONSTRAINT fk_deputy_chunk_skill FOREIGN KEY (skill_id) REFERENCES deputy_distilled_skills(skill_id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
CREATE TABLE IF NOT EXISTS deputy_cross_book_discoveries (
 discovery_id CHAR(128) CHARACTER SET ascii COLLATE ascii_bin PRIMARY KEY,
 book_a VARCHAR(255) NOT NULL, book_b VARCHAR(255) NOT NULL,
 evidence_a CHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 evidence_b CHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 claim_a CHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 claim_b CHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,
 similarity_billionths BIGINT UNSIGNED NOT NULL, discovery_score_ppm INT UNSIGNED NOT NULL,
 review_status VARCHAR(64) NOT NULL DEFAULT 'hypothesis_pending_approval',
 created_at TIMESTAMP(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
 INDEX idx_deputy_discovery_review (review_status,discovery_score_ppm,discovery_id),
 INDEX idx_deputy_discovery_books (book_a,book_b)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS benchmark_runs (
 id CHAR(36) PRIMARY KEY, kind VARCHAR(32) NOT NULL, status VARCHAR(32) NOT NULL,
 requested_by VARCHAR(255) NOT NULL, started_at TIMESTAMP(6) NOT NULL DEFAULT CURRENT_TIMESTAMP(6),
 finished_at TIMESTAMP(6) NULL, elapsed_ms BIGINT UNSIGNED NOT NULL DEFAULT 0,
 output MEDIUMTEXT NOT NULL, INDEX idx_benchmark_started (started_at,id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS fast_aq_entries (
    id CHAR(36) NOT NULL PRIMARY KEY,
    question TEXT NOT NULL,
    answer LONGTEXT NOT NULL,
    language VARCHAR(16) NOT NULL,
    status VARCHAR(32) NOT NULL DEFAULT 'draft',
    evidence_json JSON NOT NULL,
    reasoning_path TEXT NULL,
    approved_by VARCHAR(255) NULL,
    approved_at TIMESTAMP NULL,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    INDEX idx_fast_aq_status (status)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS fast_aq_vectors (
    model_key CHAR(128) CHARACTER SET ascii NOT NULL,
    question_key CHAR(128) CHARACTER SET ascii NOT NULL,
    vector LONGBLOB NOT NULL,
    PRIMARY KEY (model_key, question_key)
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS fast_aq_duplicate_keys (
    fingerprint CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NOT NULL PRIMARY KEY
) ENGINE=InnoDB;

CREATE TABLE IF NOT EXISTS knowledge_settings (
    `key` VARCHAR(128) NOT NULL PRIMARY KEY,
    `value` TEXT NOT NULL,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS knowledge_books (
    id CHAR(36) NOT NULL PRIMARY KEY,
    title VARCHAR(500) NOT NULL,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    original_filename VARCHAR(500),
    author VARCHAR(255),
    language VARCHAR(64),
    subject VARCHAR(255),
    edition VARCHAR(100),
    category VARCHAR(100),
    file_type VARCHAR(32),
    file_size BIGINT,
    total_pages INT DEFAULT 0,
    total_chunks INT DEFAULT 0,
    total_vectors INT DEFAULT 0,
    embedding_model VARCHAR(128),
    embedding_version VARCHAR(64),
    content_hash VARCHAR(64),
    index_file VARCHAR(1000),
    status VARCHAR(32) NOT NULL DEFAULT 'uploaded',
    error_message TEXT,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    updated_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP ON UPDATE CURRENT_TIMESTAMP,
    indexed_at TIMESTAMP NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS knowledge_chapters (
    id CHAR(36) NOT NULL PRIMARY KEY,
    book_id CHAR(36) NOT NULL,
    chapter_index INT NOT NULL,
    title VARCHAR(500),
    CONSTRAINT fk_chapter_book FOREIGN KEY (book_id) REFERENCES knowledge_books(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS knowledge_sections (
    id CHAR(36) NOT NULL PRIMARY KEY,
    chapter_id CHAR(36) NOT NULL,
    section_index INT NOT NULL,
    title VARCHAR(500),
    CONSTRAINT fk_section_chapter FOREIGN KEY (chapter_id) REFERENCES knowledge_chapters(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS knowledge_chunks (
    id CHAR(36) NOT NULL PRIMARY KEY,
    book_id CHAR(36) NOT NULL,
    chapter_id CHAR(36),
    section_id CHAR(36),
    chunk_index INT NOT NULL,
    page_number INT,
    chapter VARCHAR(255),
    heading VARCHAR(500),
    text TEXT NOT NULL,
    token_count INT DEFAULT 0,
    vector_id CHAR(36),
    CONSTRAINT fk_chunk_book FOREIGN KEY (book_id) REFERENCES knowledge_books(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS knowledge_vectors (
    id CHAR(36) NOT NULL PRIMARY KEY,
    chunk_id CHAR(36) NOT NULL,
    vector LONGBLOB NOT NULL,
    dim INT NOT NULL,
    dtype VARCHAR(16) NOT NULL DEFAULT 'float32',
    model_id VARCHAR(128),
    model_version VARCHAR(64),
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT fk_vector_chunk FOREIGN KEY (chunk_id) REFERENCES knowledge_chunks(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS knowledge_indexes (
    id CHAR(36) NOT NULL PRIMARY KEY,
    book_id CHAR(36) NOT NULL UNIQUE,
    index_type VARCHAR(32) NOT NULL DEFAULT 'IndexFlatL2',
    index_file VARCHAR(1000) NOT NULL,
    vector_count INT NOT NULL DEFAULT 0,
    dim INT NOT NULL,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT fk_index_book FOREIGN KEY (book_id) REFERENCES knowledge_books(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;

CREATE TABLE IF NOT EXISTS knowledge_processing_logs (
    id CHAR(36) NOT NULL PRIMARY KEY,
    book_id CHAR(36) NULL,
    action VARCHAR(64) NOT NULL,
    message TEXT,
    created_at TIMESTAMP NOT NULL DEFAULT CURRENT_TIMESTAMP,
    CONSTRAINT fk_log_book FOREIGN KEY (book_id) REFERENCES knowledge_books(id) ON DELETE SET NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
"#;

#[derive(Debug, Clone)]
pub struct Book {
    pub id: String,
    pub title: String,
    pub is_active: bool,
    pub original_filename: Option<String>,
    pub author: Option<String>,
    pub language: Option<String>,
    pub subject: Option<String>,
    pub edition: Option<String>,
    pub category: Option<String>,
    pub file_type: Option<String>,
    pub file_size: Option<i64>,
    pub total_pages: i32,
    pub total_chunks: i32,
    pub total_vectors: i32,
    pub embedding_model: Option<String>,
    pub embedding_version: Option<String>,
    pub index_file: Option<String>,
    pub status: String,
    pub error_message: Option<String>,
}

static RETRIEVAL_EPOCH:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(0);
static RETRIEVAL_FENCE:std::sync::RwLock<()>=std::sync::RwLock::new(());
pub(crate) fn retrieval_read_fence()->Result<std::sync::RwLockReadGuard<'static,()>,String>{
    RETRIEVAL_FENCE.read().map_err(|_|"retrieval fence poisoned".into())
}
pub(crate) fn retrieval_epoch()->u64{RETRIEVAL_EPOCH.load(std::sync::atomic::Ordering::SeqCst)}
fn retrieval_write_fence()->Result<std::sync::RwLockWriteGuard<'static,()>,String>{
    let guard=RETRIEVAL_FENCE.write().map_err(|_|"retrieval fence poisoned".to_owned())?;
    RETRIEVAL_EPOCH.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
    Ok(guard)
}
pub struct Mysql {
    pool: Pool,
}

impl Mysql {
    pub fn new() -> Result<Self, String> {
        let url = db_config_from_env()?;
        let opts = mysql::Opts::from_url(&url).map_err(|e| format!("mysql opts: {}", e))?;
        let pool = Pool::new(opts).map_err(|e| format!("mysql pool: {}", e))?;
        let mut conn = pool.get_conn().map_err(|e| format!("mysql connect: {}", e))?;
        conn.exec_drop("SELECT 1", ()).map_err(|e| format!("mysql ping: {}", e))?;
        Ok(Self { pool })
    }

    pub fn init_schema(&self) -> Result<(), String> {
        let mut conn = self.pool.get_conn().map_err(|e| e.to_string())?;
        for stmt in SCHEMA.split(';') {
            let stmt = stmt.trim();
            if stmt.is_empty() {
                continue;
            }
            conn.exec_drop(stmt, ()).map_err(|e| format!("schema: {}", e))?;
        }
        migrate_skill_lifecycle(&mut conn)?;
        // Madar-LLM v2 registry migration (Step 2): per-track active slot,
        // artifact integrity, per-language evaluation provenance, heartbeat.
        for (column,definition) in [
            ("weights_sha256","CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL"),
            ("gguf_sha256","CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL"),
            ("weights_bytes","BIGINT UNSIGNED NULL"),
            ("gguf_bytes","BIGINT UNSIGNED NULL"),
            ("eval_fa_ppm","INT UNSIGNED NULL"),("eval_en_ppm","INT UNSIGNED NULL"),("eval_ar_ppm","INT UNSIGNED NULL"),
            ("reasoning_fa_ppm","INT UNSIGNED NULL"),("reasoning_en_ppm","INT UNSIGNED NULL"),("reasoning_ar_ppm","INT UNSIGNED NULL"),
            ("evaluator_id","VARCHAR(191) NULL"),
            ("eval_set_digest","CHAR(64) CHARACTER SET ascii COLLATE ascii_bin NULL"),
            ("heartbeat_at","TIMESTAMP(6) NULL"),
            ("failure_reason","VARCHAR(500) NULL"),
        ]{
            let exists:Option<u64>=conn.query_first("SELECT COUNT(*) FROM information_schema.COLUMNS WHERE TABLE_SCHEMA=DATABASE() AND TABLE_NAME='model_registry' AND COLUMN_NAME=?",&(column,)).map_err(|e|e.to_string())?;
            if exists==Some(0){
                conn.query_drop(format!("ALTER TABLE model_registry ADD COLUMN {column} {definition}")).map_err(|e|e.to_string())?;
            }
        }
        let generation:Option<String>=conn.query_first("SELECT GENERATION_EXPRESSION FROM information_schema.COLUMNS WHERE TABLE_SCHEMA=DATABASE() AND TABLE_NAME='model_registry' AND COLUMN_NAME='active_slot'").map_err(|e|e.to_string())?;
        if !generation.as_deref().unwrap_or("").contains("nightly_experience"){
            conn.query_drop("ALTER TABLE model_registry MODIFY COLUMN active_slot TINYINT GENERATED ALWAYS AS (CASE WHEN status='active' AND track='weekly_books' THEN 1 WHEN status='active' AND track='nightly_experience' THEN 2 ELSE NULL END) STORED").map_err(|e|e.to_string())?;
        }
        let reasoning_col:Option<u64>=conn.query_first("SELECT COUNT(*) FROM information_schema.COLUMNS WHERE TABLE_SCHEMA=DATABASE() AND TABLE_NAME='fast_aq_entries' AND COLUMN_NAME='reasoning_path'").map_err(|e|e.to_string())?;
        if reasoning_col==Some(0){
            conn.query_drop("ALTER TABLE fast_aq_entries ADD COLUMN reasoning_path TEXT NULL").map_err(|e|e.to_string())?;
        }
        let fulltext:Option<u64>=conn.query_first("SELECT COUNT(*) FROM information_schema.STATISTICS WHERE TABLE_SCHEMA=DATABASE() AND TABLE_NAME='knowledge_chunks' AND INDEX_NAME='idx_knowledge_chunks_fulltext'").map_err(|e|e.to_string())?;
        if fulltext==Some(0){
            conn.query_drop("ALTER TABLE knowledge_chunks ADD FULLTEXT INDEX idx_knowledge_chunks_fulltext (text)").map_err(|e|e.to_string())?;
        }
        let definition:Vec<(String,String)>=conn.query("SELECT COLUMN_NAME,INDEX_TYPE FROM information_schema.STATISTICS WHERE TABLE_SCHEMA=DATABASE() AND TABLE_NAME='knowledge_chunks' AND INDEX_NAME='idx_knowledge_chunks_fulltext' ORDER BY SEQ_IN_INDEX").map_err(|e|e.to_string())?;
        if definition!=vec![("text".to_owned(),"FULLTEXT".to_owned())]{return Err("unexpected retrieval index definition".into());}
        // Register existing entries without deleting historical duplicates.
        let existing: Vec<(String, String)> = conn.query("SELECT question, answer FROM fast_aq_entries").map_err(|e| e.to_string())?;
        for (question, answer) in existing {
            conn.exec_drop("INSERT INTO fast_aq_duplicate_keys (fingerprint) VALUES (SHA2(?, 256)) ON DUPLICATE KEY UPDATE fingerprint = fingerprint",
                (fast_aq_key(&question, &answer),)).map_err(|e| e.to_string())?;
        }
        // Idempotent migration for existing databases created before content_hash.
        let has_col: Option<i64> = conn.exec_first(
            "SELECT COUNT(*) FROM information_schema.COLUMNS
             WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'knowledge_books'
               AND COLUMN_NAME = 'content_hash'", (),
        ).map_err(|e| format!("schema check: {}", e))?.flatten();
        if has_col.unwrap_or(0) == 0 {
            conn.exec_drop("ALTER TABLE knowledge_books ADD COLUMN content_hash VARCHAR(64)", ())
                .map_err(|e| format!("migration content_hash: {}", e))?;
        }
        let active_col: Option<u64> = conn.query_first("SELECT COUNT(*) FROM information_schema.COLUMNS WHERE TABLE_SCHEMA=DATABASE() AND TABLE_NAME='knowledge_books' AND COLUMN_NAME='is_active'").map_err(|e| e.to_string())?;
        if active_col.unwrap_or(0) == 0 {
            conn.query_drop("ALTER TABLE knowledge_books ADD COLUMN is_active BOOLEAN NOT NULL DEFAULT TRUE").map_err(|e| e.to_string())?;
        }
        // Allow deletion audit logs to survive book deletion (ON DELETE SET NULL).
        let nullable: Option<String> = conn.exec_first(
            "SELECT IS_NULLABLE FROM information_schema.COLUMNS
             WHERE TABLE_SCHEMA = DATABASE() AND TABLE_NAME = 'knowledge_processing_logs'
               AND COLUMN_NAME = 'book_id'", (),
        ).map_err(|e| format!("schema check logs: {}", e))?.flatten();
        if nullable.as_deref() == Some("NO") {
            conn.exec_drop("ALTER TABLE knowledge_processing_logs DROP FOREIGN KEY fk_log_book", ())
                .map_err(|e| format!("migration drop fk_log_book: {}", e))?;
            conn.exec_drop("ALTER TABLE knowledge_processing_logs MODIFY COLUMN book_id CHAR(36) NULL", ())
                .map_err(|e| format!("migration nullable log book_id: {}", e))?;
            conn.exec_drop("ALTER TABLE knowledge_processing_logs ADD CONSTRAINT fk_log_book FOREIGN KEY (book_id) REFERENCES knowledge_books(id) ON DELETE SET NULL", ())
                .map_err(|e| format!("migration add fk_log_book: {}", e))?;
        }
        Ok(())
    }

    fn conn(&self) -> Result<mysql::PooledConn, String> {
        self.pool.get_conn().map_err(|e| e.to_string())
    }

    /// Only approved entries with an exact question and currently indexed evidence.
    /// Ambiguous matches are deliberately ignored.
    pub fn approve_fast_aq(&self, id: &str, reviewer: &str) -> Result<bool, String> {
        let mut conn = self.conn()?;
        let mut tx = conn.start_transaction(mysql::TxOpts::default()).map_err(|e| e.to_string())?;
        let evidence: Option<String> = tx.exec_first("SELECT CAST(evidence_json AS CHAR) FROM fast_aq_entries WHERE id=? AND status='draft' FOR UPDATE", (id,)).map_err(|e| e.to_string())?;
        let Some(evidence) = evidence else { return Ok(false); };
        let Some(parsed) = crate::json::Json::parse(&evidence) else { return Ok(false); };
        let Some(ids) = parsed.as_array() else { return Ok(false); };
        if ids.is_empty() || reviewer.trim().is_empty() { return Ok(false); }
        for value in ids {
            let Some(book_id) = value.as_str() else { return Ok(false); };
            let found: Option<String> = tx.exec_first("SELECT id FROM knowledge_books WHERE id=? AND is_active=TRUE AND status='indexed' AND indexed_at IS NOT NULL FOR UPDATE", (book_id,)).map_err(|e| e.to_string())?;
            if found.is_none() { return Ok(false); }
        }
        tx.exec_drop("UPDATE fast_aq_entries SET status='approved', approved_by=?, approved_at=CURRENT_TIMESTAMP WHERE id=? AND status='draft'", (reviewer, id)).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(true)
    }

    pub fn fast_aq_vector(&self, model: &str, question: &str) -> Result<Option<Vec<u8>>, String> {
        self.conn()?.exec_first("SELECT vector FROM fast_aq_vectors WHERE model_key=? AND question_key=?", (model, question)).map_err(|e| e.to_string())
    }
    pub fn save_fast_aq_vector(&self, model: &str, question: &str, vector: &[u8]) -> Result<(), String> {
        self.conn()?.exec_drop("INSERT INTO fast_aq_vectors (model_key,question_key,vector) VALUES (?,?,?) ON DUPLICATE KEY UPDATE vector=VALUES(vector)", (model,question,vector)).map_err(|e| e.to_string())
    }

    pub fn fast_aq_semantic_questions(&self) -> Result<Vec<String>, String> {
        self.conn()?.query("SELECT DISTINCT question FROM fast_aq_entries WHERE status='approved' AND approved_at IS NOT NULL AND approved_by IS NOT NULL ORDER BY question LIMIT 10001")
            .map_err(|e| e.to_string())
    }

    pub fn fast_aq_candidate(&self, question: &str) -> Result<Option<(String, String, String)>, String> {
        let rows: Vec<(String, String, String, String)> = self.conn()?.exec(
            "SELECT id, question, answer, CAST(evidence_json AS CHAR) FROM fast_aq_entries WHERE status='approved' AND approved_at IS NOT NULL AND approved_by IS NOT NULL AND BINARY question = BINARY ? LIMIT 2",
            (question,),
        ).map_err(|e| e.to_string())?;
        if rows.len() != 1 { return Ok(None); }
        let (id, _, answer, evidence) = rows.into_iter().next().unwrap();
        self.validate_fast_aq_evidence(id, answer, evidence)
    }

    pub fn fast_aq_candidate_by_id(&self, question: &str, id: &str) -> Result<Option<(String,String,String)>,String> {
        let row: Option<(String,String,String)> = self.conn()?.exec_first(
            "SELECT a.id, a.answer, CAST(a.evidence_json AS CHAR) FROM fast_aq_entries a WHERE a.id=? AND a.status='approved' AND a.approved_at IS NOT NULL AND a.approved_by IS NOT NULL AND BINARY a.question=BINARY ? AND NOT EXISTS (SELECT 1 FROM fast_aq_entries b WHERE b.id<>a.id AND b.status='approved' AND b.approved_at IS NOT NULL AND b.approved_by IS NOT NULL AND BINARY b.question=BINARY a.question)",
            (id,question),
        ).map_err(|e| e.to_string())?;
        match row {
            Some((id,answer,evidence)) => self.validate_fast_aq_evidence(id,answer,evidence),
            None => Ok(None),
        }
    }

    fn validate_fast_aq_evidence(&self, id: String, answer: String, evidence: String) -> Result<Option<(String,String,String)>,String> {
        let Some(parsed) = crate::json::Json::parse(&evidence) else { return Ok(None); };
        let Some(ids) = parsed.as_array() else { return Ok(None); };
        if ids.is_empty() { return Ok(None); }
        let mut conn = self.conn()?;
        for value in ids {
            let Some(book_id) = value.as_str() else { return Ok(None); };
            let valid: Option<u64> = conn.exec_first(
                "SELECT COUNT(*) FROM knowledge_books b JOIN fast_aq_entries a ON a.id=? WHERE b.id=? AND b.is_active=TRUE AND b.status='indexed' AND b.indexed_at IS NOT NULL AND b.updated_at < a.approved_at AND b.indexed_at < a.approved_at",
                (&id, book_id),
            ).map_err(|e| e.to_string())?;
            if valid != Some(1) { return Ok(None); }
        }
        Ok(Some((id, answer, evidence)))
    }

    pub fn list_fast_aq(&self) -> Result<Vec<(String, String, String, String, String, String)>, String> {
        self.conn()?.query("SELECT id, question, answer, language, status, CAST(created_at AS CHAR) FROM fast_aq_entries ORDER BY created_at DESC, id DESC LIMIT 200")
            .map_err(|e| e.to_string())
    }

    pub fn insert_fast_aq_draft(&self, question: &str, answer: &str, language: &str, evidence: &str) -> Result<Option<String>, String> {
        let id = simple_uuid();
        let mut conn = self.conn()?;
        let mut tx = conn.start_transaction(mysql::TxOpts::default()).map_err(|e| e.to_string())?;
        match tx.exec_drop("INSERT INTO fast_aq_duplicate_keys (fingerprint) VALUES (SHA2(?, 256))", (fast_aq_key(question, answer),)) {
            Ok(()) => (),
            Err(mysql::Error::MySqlError(e)) if e.code == 1062 => return Ok(None),
            Err(e) => return Err(e.to_string()),
        }
        tx.exec_drop(
            "INSERT INTO fast_aq_entries (id, question, answer, language, evidence_json, status) VALUES (?, ?, ?, ?, ?, 'draft')",
            (&id, question, answer, language, evidence),
        ).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(Some(id))
    }

    // ---------- settings ----------
    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        let mut conn = self.conn()?;
        conn.exec_drop(
            "INSERT INTO knowledge_settings (`key`, `value`) VALUES (?, ?)
             ON DUPLICATE KEY UPDATE `value` = VALUES(`value`), updated_at = CURRENT_TIMESTAMP",
            (key, value),
        )
        .map_err(|e| format!("set_setting: {}", e))
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, String> {
        let mut conn = self.conn()?;
        let row: Option<Row> = conn
            .exec_first("SELECT `value` FROM knowledge_settings WHERE `key` = ?", (key,))
            .map_err(|e| format!("get_setting: {}", e))?;
        Ok(row.map(|r| r.get("value")).flatten())
    }

    // ---------- books ----------
    pub fn insert_book(&self, b: &Book) -> Result<(), String> {
        let mut conn = self.conn()?;
        conn.exec_drop(
            "INSERT INTO knowledge_books
             (id, title, original_filename, author, language, subject, edition, category,
              file_type, file_size, total_pages, total_chunks)
             VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",
            (
                &b.id, &b.title, &b.original_filename, &b.author, &b.language, &b.subject,
                &b.edition, &b.category, &b.file_type, &b.file_size, &b.total_pages,
                &b.total_chunks,
            ),
        )
        .map_err(|e| format!("insert_book_core: {}", e))?;
        conn.exec_drop(
            "UPDATE knowledge_books
             SET total_vectors = ?, embedding_model = ?, embedding_version = ?,
                 index_file = ?, status = ?, error_message = ?,
                 updated_at = CURRENT_TIMESTAMP
             WHERE id = ?",
            (
                &b.total_vectors, &b.embedding_model, &b.embedding_version, &b.index_file,
                &b.status, &b.error_message, &b.id,
            ),
        )
        .map_err(|e| format!("insert_book_meta: {}", e))
    }

    pub fn set_book_active(&self, id: &str, active: bool) -> Result<bool, String> {
        let _retrieval_write=retrieval_write_fence()?;
        let mut conn = self.conn()?;
        let mut tx = conn.start_transaction(mysql::TxOpts::default()).map_err(|e| e.to_string())?;
        let old: Option<bool> = tx.exec_first("SELECT is_active FROM knowledge_books WHERE id=? FOR UPDATE", (id,)).map_err(|e| e.to_string())?;
        if let Some(old) = old {
            if !active {
                let book:Option<String>=tx.exec_first("SELECT id FROM knowledge_books WHERE id=?",(id,)).map_err(|e|e.to_string())?;
                if let Some(book)=book{invalidate_book_skills_tx(&mut tx,&book)?;}
            }
            if old != active {
                tx.exec_drop("UPDATE knowledge_books SET is_active=?, updated_at=CURRENT_TIMESTAMP WHERE id=?", (active,id)).map_err(|e| e.to_string())?;
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
        Ok(old.is_some())
    }

    pub fn list_books(&self) -> Result<Vec<Book>, String> {
        let mut conn = self.conn()?;
        let rows: Vec<Row> = conn
            .query("SELECT id, title, original_filename, author, language, subject, edition,
                           category, file_type, file_size, total_pages, total_chunks,
                           total_vectors, embedding_model, embedding_version, index_file,
                           status, error_message, is_active
                    FROM knowledge_books ORDER BY created_at DESC")
            .map_err(|e| format!("list_books: {}", e))?;
        Ok(rows.into_iter().map(Book::from_row).collect())
    }

    pub fn get_book(&self, id: &str) -> Result<Option<Book>, String> {
        let mut conn = self.conn()?;
        let row: Option<Row> = conn
            .exec_first(
                "SELECT id, title, original_filename, author, language, subject, edition,
                          category, file_type, file_size, total_pages, total_chunks,
                          total_vectors, embedding_model, embedding_version, index_file,
                          status, error_message, is_active
                   FROM knowledge_books WHERE id = ?",
                (id,),
            )
            .map_err(|e| format!("get_book: {}", e))?;
        Ok(row.map(Book::from_row))
    }

    pub fn update_book_status(
        &self,
        id: &str,
        status: &str,
        chunks: i32,
        vectors: i32,
        index_file: Option<&str>,
        error: Option<&str>,
        indexed: bool,
    ) -> Result<(), String> {
        let _retrieval_write=retrieval_write_fence()?;
        let mut conn = self.conn()?;
        conn.exec_drop(
            "UPDATE knowledge_books
             SET status = ?, total_chunks = ?, total_vectors = ?,
                 index_file = COALESCE(?, index_file), error_message = ?,
                 updated_at = CURRENT_TIMESTAMP,
                 indexed_at = CASE WHEN ? THEN CURRENT_TIMESTAMP ELSE indexed_at END
             WHERE id = ?",
            (status, chunks, vectors, index_file, error, indexed, id),
        )
        .map_err(|e| format!("update_book_status: {}", e))
    }

    pub fn delete_book(&self, id: &str) -> Result<(), String> {
        let _retrieval_write=retrieval_write_fence()?;
        // Child rows use ON DELETE CASCADE; the index file itself is removed by the caller.
        let mut conn = self.conn()?;
        let mut tx=conn.start_transaction(mysql::TxOpts::default()).map_err(|e|e.to_string())?;
        let canonical:Option<String>=tx.exec_first("SELECT id FROM knowledge_books WHERE id=? FOR UPDATE",(id,)).map_err(|e|e.to_string())?;
        if let Some(book)=canonical {invalidate_book_skills_tx(&mut tx,&book)?;}
        tx.exec_drop("DELETE FROM knowledge_books WHERE id = ?", (id,))
            .map_err(|e| format!("delete_book: {}", e))?;
        tx.commit().map_err(|e|e.to_string())
    }
}

// ---------- chunks / vectors ----------
pub struct ChunkInsert {
    pub id: String,
    pub book_id: String,
    pub chapter_id: Option<String>,
    pub section_id: Option<String>,
    pub chunk_index: i32,
    pub page_number: Option<i32>,
    pub chapter: Option<String>,
    pub heading: Option<String>,
    pub text: String,
    pub token_count: i32,
    pub vector: Vec<u8>, // float32 little-endian, dim*4 bytes
    pub dim: i32,
    pub model_id: Option<String>,
    pub model_version: Option<String>,
}

impl Mysql {
    pub fn insert_chunk_with_vector(&self, c: &ChunkInsert) -> Result<(), String> {
        let _retrieval_write=retrieval_write_fence()?;
        let mut conn = self.conn()?;
        let vector_id = c.id.clone(); // reuse chunk id as vector id
        conn.exec_drop(
            "INSERT INTO knowledge_chunks
             (id, book_id, chapter_id, section_id, chunk_index, page_number, chapter,
              heading, text, token_count)
             VALUES (?,?,?,?,?,?,?,?,?,?)",
            (
                &c.id, &c.book_id, &c.chapter_id, &c.section_id, &c.chunk_index,
                &c.page_number, &c.chapter, &c.heading, &c.text, &c.token_count,
            ),
        )
        .map_err(|e| format!("insert_chunk: {}", e))?;
        conn.exec_drop(
            "INSERT INTO knowledge_vectors
             (id, chunk_id, vector, dim, dtype, model_id, model_version)
             VALUES (?,?,?,?,'float32',?,?)",
            (
                &vector_id, &c.id, &c.vector, &c.dim, &c.model_id, &c.model_version,
            ),
        )
        .map_err(|e| format!("insert_vector: {}", e))?;
        conn.exec_drop(
            "UPDATE knowledge_books SET total_chunks = total_chunks + 1,
                 total_vectors = total_vectors + 1, updated_at = CURRENT_TIMESTAMP
             WHERE id = ?",
            (&c.book_id,),
        )
        .map_err(|e| format!("update_book_counts: {}", e))?;
        Ok(())
    }

    // ---------- logs ----------
    pub fn insert_log(&self, book_id: Option<&str>, action: &str, message: Option<&str>) -> Result<(), String> {
        let mut conn = self.conn()?;
        conn.exec_drop(
            "INSERT INTO knowledge_processing_logs (id, book_id, action, message)
             VALUES (?,?,?,?)",
            (simple_uuid(), book_id, action, message),
        )
        .map_err(|e| format!("insert_log: {}", e))
    }

    // ---------- chapters / sections ----------
    pub fn insert_chapter(&self, book_id: &str, chapter_index: i32, title: &str) -> Result<String, String> {
        let id = simple_uuid();
        let mut conn = self.conn()?;
        conn.exec_drop(
            "INSERT INTO knowledge_chapters (id, book_id, chapter_index, title) VALUES (?,?,?,?)",
            (&id, book_id, chapter_index, title),
        )
        .map_err(|e| format!("insert_chapter: {}", e))?;
        Ok(id)
    }

    pub fn insert_section(&self, chapter_id: &str, section_index: i32, title: &str) -> Result<(), String> {
        let id = simple_uuid();
        let mut conn = self.conn()?;
        conn.exec_drop(
            "INSERT INTO knowledge_sections (id, chapter_id, section_index, title) VALUES (?,?,?,?)",
            (&id, chapter_id, section_index, title),
        )
        .map_err(|e| format!("insert_section: {}", e))
    }

    // ---------- vector / chunk retrieval ----------
    /// All (chunk_id, vector_bytes, dim) rows, optionally scoped to one book.
    pub fn get_vectors(&self, book_id: Option<&str>) -> Result<Vec<(String, Vec<u8>, i32)>, String> {
        let mut conn = self.conn()?;
        let rows: Vec<Row> = match book_id {
            Some(bid) => conn.exec(
                "SELECT v.chunk_id, v.vector, v.dim FROM knowledge_vectors v
                 JOIN knowledge_chunks c ON c.id = v.chunk_id
                 WHERE c.book_id = ? ORDER BY c.chunk_index",
                (bid,),
            ).map_err(|e| format!("get_vectors(book): {}", e))?,
            None => conn.query(
                "SELECT v.chunk_id, v.vector, v.dim FROM knowledge_vectors v JOIN knowledge_chunks c ON c.id=v.chunk_id JOIN knowledge_books b ON b.id=c.book_id WHERE b.is_active=TRUE"
            ).map_err(|e| format!("get_vectors(all): {}", e))?,
        };
        Ok(rows.into_iter().map(|r| {
            (r.get("chunk_id").unwrap_or_default(), r.get("vector").unwrap_or_default(), r.get("dim").unwrap_or(0))
        }).collect())
    }

    /// All (chunk_id, book_id, text, chapter, heading, page_number) for retrieval/reranking.
    pub fn get_chunks(&self, book_id: Option<&str>) -> Result<Vec<crate::pipeline::ChunkMeta>, String> {
        let mut conn = self.conn()?;
        let rows: Vec<Row> = match book_id {
            Some(bid) => conn.exec(
                "SELECT id, book_id, text, chapter, heading, page_number FROM knowledge_chunks
                 WHERE book_id = ? ORDER BY chunk_index", (bid,),
            ).map_err(|e| format!("get_chunks(book): {}", e))?,
            None => conn.query(
                "SELECT id, book_id, text, chapter, heading, page_number FROM knowledge_chunks"
            ).map_err(|e| format!("get_chunks(all): {}", e))?,
        };
        Ok(rows.into_iter().map(|r| crate::pipeline::ChunkMeta {
            id: r.get("id").unwrap_or_default(),
            book_id: r.get("book_id").unwrap_or_default(),
            text: r.get("text").unwrap_or_default(),
            chapter: r.get::<Option<String>, _>("chapter").flatten(),
            heading: r.get::<Option<String>, _>("heading").flatten(),
            page_number: r.get::<Option<i32>, _>("page_number").flatten().unwrap_or(0),
        }).collect())
    }

    pub fn get_chunk_by_id(&self, id: &str) -> Result<Option<crate::pipeline::ChunkMeta>, String> {
        let mut conn = self.conn()?;
        let row: Option<Row> = conn.exec_first(
            "SELECT id, book_id, text, chapter, heading, page_number FROM knowledge_chunks WHERE id = ?",
            (id,),
        ).map_err(|e| format!("get_chunk_by_id: {}", e))?;
        Ok(row.map(|r| crate::pipeline::ChunkMeta {
            id: r.get("id").unwrap_or_default(),
            book_id: r.get("book_id").unwrap_or_default(),
            text: r.get("text").unwrap_or_default(),
            chapter: r.get::<Option<String>, _>("chapter").flatten(),
            heading: r.get::<Option<String>, _>("heading").flatten(),
            page_number: r.get::<Option<i32>, _>("page_number").flatten().unwrap_or(0),
        }))
    }

    pub fn clear_book_chunks(&self, book_id: &str) -> Result<(), String> {
        let _retrieval_write=retrieval_write_fence()?;
        let mut conn = self.conn()?;
        let mut tx=conn.start_transaction(mysql::TxOpts::default()).map_err(|e|e.to_string())?;
        let canonical:Option<String>=tx.exec_first("SELECT id FROM knowledge_books WHERE id=? FOR UPDATE",(book_id,)).map_err(|e|e.to_string())?;
        if let Some(book)=canonical {invalidate_book_skills_tx(&mut tx,&book)?;}
        tx.exec_drop("DELETE FROM knowledge_chunks WHERE book_id = ?", (book_id,))
            .map_err(|e| format!("clear_book_chunks: {}", e))?;
        tx.exec_drop(
            "UPDATE knowledge_books SET total_chunks = 0, total_vectors = 0,
             indexed_at = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
            (book_id,),
        )
        .map_err(|e| format!("reset_book_counts: {}", e))?;
        tx.commit().map_err(|e|e.to_string())
    }

    pub fn get_logs(&self, book_id: Option<&str>, limit: i32) -> Result<Vec<(String, Option<String>, String, String)>, String> {
        let mut conn = self.conn()?;
        let rows: Vec<Row> = match book_id {
            Some(bid) => conn.exec(
                "SELECT id, book_id, action, COALESCE(message,'') FROM knowledge_processing_logs
                 WHERE book_id = ? ORDER BY created_at DESC LIMIT ?", (bid, limit),
            ).map_err(|e| format!("get_logs(book): {}", e))?,
            None => conn.exec(
                "SELECT id, book_id, action, COALESCE(message,'') FROM knowledge_processing_logs
                 ORDER BY created_at DESC LIMIT ?", (limit,),
            ).map_err(|e| format!("get_logs(all): {}", e))?,
        };
        Ok(rows.into_iter().map(|r| (
            r.get("id").unwrap_or_default(),
            r.get::<Option<String>, _>("book_id").flatten(),
            r.get("action").unwrap_or_default(),
            r.get(3).unwrap_or_default(),
        )).collect())
    }

    pub fn get_index_info(&self, book_id: &str) -> Result<Option<(String, String, i32)>, String> {
        let mut conn = self.conn()?;
        let row: Option<Row> = conn.exec_first(
            "SELECT i.index_type, COALESCE(CAST(b.indexed_at AS CHAR), '') AS indexed_at, i.vector_count
             FROM knowledge_books b LEFT JOIN knowledge_indexes i ON i.book_id = b.id
             WHERE b.id = ?", (book_id,),
        ).map_err(|e| format!("get_index_info: {}", e))?;
        Ok(row.map(|r| (
            r.get::<Option<String>, _>("index_type").flatten().unwrap_or_default(),
            r.get::<Option<String>, _>("indexed_at").flatten().unwrap_or_default(),
            r.get::<Option<i32>, _>("vector_count").flatten().unwrap_or(0),
        )))
    }

    pub fn get_book_file_info(&self, id: &str) -> Result<Option<(String, Option<String>, Option<String>)>, String> {
        let mut conn = self.conn()?;
        let row: Option<Row> = conn.exec_first(
            "SELECT original_filename, content_hash, embedding_model FROM knowledge_books WHERE id = ?",
            (id,),
        ).map_err(|e| format!("get_book_file_info: {}", e))?;
        Ok(row.map(|r| (
            r.get::<Option<String>, _>("original_filename").flatten().unwrap_or_default(),
            r.get("content_hash"),
            r.get::<Option<String>, _>("embedding_model").flatten(),
        )))
    }

    pub fn set_content_hash(&self, id: &str, hash: &str, model: &str, version: &str) -> Result<(), String> {
        let _retrieval_write=retrieval_write_fence()?;
        let mut conn = self.conn()?;
        let mut tx=conn.start_transaction(mysql::TxOpts::default()).map_err(|e|e.to_string())?;
        let canonical:Option<String>=tx.exec_first("SELECT id FROM knowledge_books WHERE id=? FOR UPDATE",(id,)).map_err(|e|e.to_string())?;
        if let Some(book)=canonical {invalidate_book_skills_tx(&mut tx,&book)?;}
        tx.exec_drop(
            "UPDATE knowledge_books SET content_hash = ?, embedding_model = ?,
             embedding_version = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
            (hash, model, version, id),
        ).map_err(|e| format!("set_content_hash: {}", e))?;
        tx.commit().map_err(|e|e.to_string())
    }

    pub fn upsert_index(&self, book_id: &str, index_type: &str, index_file: &str, count: i32, dim: i32) -> Result<(), String> {
        let mut conn = self.conn()?;
        conn.exec_drop(
            "INSERT INTO knowledge_indexes (id, book_id, index_type, index_file, vector_count, dim)
             VALUES (?,?,?,?,?,?)
             ON DUPLICATE KEY UPDATE index_type=VALUES(index_type), index_file=VALUES(index_file),
                 vector_count=VALUES(vector_count), dim=VALUES(dim), created_at=CURRENT_TIMESTAMP",
            (simple_uuid(), book_id, index_type, index_file, count, dim),
        )
        .map_err(|e| format!("upsert_index: {}", e))
    }
}

/// Deterministic UUID v4-like identifier using time + process id + atomic counter.
pub fn simple_uuid() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let pid = std::process::id() as u64;
    format!("{:08x}-{:04x}-4{:03x}-8{:03x}-{:012x}",
        (t >> 32) as u32, t as u16, (t ^ pid) as u16 & 0x0fff, (n ^ pid) as u16 & 0x0fff,
        ((t ^ (n << 17)) & 0xffff_ffff_ffff))
}

impl Book {
    fn from_row(row: Row) -> Self {
        Self {
            id: row.get("id").expect("id not null"),
            title: row.get("title").expect("title not null"),
            is_active: row.get("is_active").expect("is_active not null"),
            original_filename: row.get::<Option<String>, _>("original_filename").flatten(),
            author: row.get::<Option<String>, _>("author").flatten(),
            language: row.get::<Option<String>, _>("language").flatten(),
            subject: row.get::<Option<String>, _>("subject").flatten(),
            edition: row.get::<Option<String>, _>("edition").flatten(),
            category: row.get::<Option<String>, _>("category").flatten(),
            file_type: row.get::<Option<String>, _>("file_type").flatten(),
            file_size: row.get::<Option<i64>, _>("file_size").flatten(),
            total_pages: row.get::<Option<i32>, _>("total_pages").flatten().unwrap_or(0),
            total_chunks: row.get::<Option<i32>, _>("total_chunks").flatten().unwrap_or(0),
            total_vectors: row.get::<Option<i32>, _>("total_vectors").flatten().unwrap_or(0),
            embedding_model: row.get::<Option<String>, _>("embedding_model").flatten(),
            embedding_version: row.get::<Option<String>, _>("embedding_version").flatten(),
            index_file: row.get::<Option<String>, _>("index_file").flatten(),
            status: row.get("status").unwrap_or_else(|| "uploaded".to_string()),
            error_message: row.get::<Option<String>, _>("error_message").flatten(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mysql_connects_and_init_schema() {
        let db = Mysql::new().expect("mysql connect");
        db.init_schema().expect("init schema");
        db.set_setting("embedding_model", "local-hash-embed")
            .expect("set setting");
        let v = db.get_setting("embedding_model").expect("get setting");
        assert_eq!(v, Some("local-hash-embed".to_string()));
        let _books = db.list_books().expect("list books");
    }
}





fn fast_aq_key(question: &str, answer: &str) -> String {
    let q = question.split_whitespace().collect::<Vec<_>>().join(" ");
    let a = answer.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("{}:{}{}", q.len(), q, a)
}

#[cfg(test)]
mod fast_aq_duplicate_tests {
    use super::fast_aq_key;
    #[test]
    fn whitespace_variants_match() {
        assert_eq!(fast_aq_key("  a  b ", "c\nd"), fast_aq_key("a b", "c d"));
        assert_ne!(fast_aq_key("a b", "c"), fast_aq_key("a b", "d"));
        assert_ne!(fast_aq_key("ab", "c"), fast_aq_key("a", "bc"));
    }
}

impl Mysql {
    pub fn benchmark_begin(&self,id:&str,kind:&str,reviewer:&str)->Result<(),String>{
        self.conn()?.exec_drop("INSERT INTO benchmark_runs(id,kind,status,requested_by,output) VALUES (?,?,'running',?,'')",(id,kind,reviewer)).map_err(|e|e.to_string())
    }
    pub fn benchmark_finish(&self,id:&str,status:&str,elapsed:u64,output:&str)->Result<(),String>{
        self.conn()?.exec_drop("UPDATE benchmark_runs SET status=?,elapsed_ms=?,output=?,finished_at=CURRENT_TIMESTAMP(6) WHERE id=? AND status='running'",(status,elapsed,output,id)).map_err(|e|e.to_string())
    }
    pub fn benchmark_history(&self)->Result<Vec<(String,String,String,String,String,Option<String>,u64,String)>,String>{
        self.conn()?.query("SELECT id,kind,status,requested_by,CAST(started_at AS CHAR),CAST(finished_at AS CHAR),elapsed_ms,output FROM benchmark_runs ORDER BY started_at DESC,id DESC LIMIT 20").map_err(|e|e.to_string())
    }
}

impl Mysql {
    /// One InnoDB statement snapshot; only an explicitly selected indexed book
    /// referenced by a still-current approved Fast A&Q entry is eligible.
    /// Approval of an answer is not blanket approval of all book contents.
    pub(crate) fn deputy_kb_rows(&self, book: &str, approval: &str)
        -> Result<Vec<crate::deputy::KbRow>, String> {
        use crate::kernel::evidence::live_snapshot::MAX_NODES;
        self.deputy_kb_rows_bounded(book, approval, MAX_NODES)
    }

    fn deputy_kb_rows_bounded(&self, book: &str, approval: &str, remaining: usize)
        -> Result<Vec<crate::deputy::KbRow>, String> {
        let rows: Vec<(String,String,String,String,String)> = self.conn()?.exec(
            r#"SELECT n.kind,n.id,n.parent_kind,n.parent_id,n.payload
            FROM (
              SELECT 'book' kind,b.id,'' parent_kind,'' parent_id,
                COALESCE(b.content_hash,'') payload,b.id book_id FROM knowledge_books b WHERE b.id=?
              UNION ALL
              SELECT 'chapter',c.id,'book',c.book_id,'',c.book_id FROM knowledge_chapters c WHERE c.book_id=?
              UNION ALL
              SELECT 'section',s.id,'chapter',c.id,'',c.book_id FROM knowledge_sections s
                JOIN knowledge_chapters c ON c.id=s.chapter_id WHERE c.book_id=?
              UNION ALL
              SELECT 'chunk',k.id,
                CASE WHEN k.section_id IS NOT NULL THEN 'section' WHEN k.chapter_id IS NOT NULL THEN 'chapter' ELSE 'book' END,
                COALESCE(k.section_id,k.chapter_id,k.book_id),
                SHA2(k.text,256),k.book_id FROM knowledge_chunks k WHERE k.book_id=?
            ) n JOIN knowledge_books b ON b.id=n.book_id
            JOIN fast_aq_entries a ON a.id=?
            WHERE b.is_active=TRUE AND b.status='indexed' AND b.indexed_at IS NOT NULL
              AND a.status='approved' AND a.approved_at IS NOT NULL
              AND a.approved_by IS NOT NULL AND TRIM(a.approved_by)<>''
              AND b.updated_at<a.approved_at AND b.indexed_at<a.approved_at
              AND JSON_TYPE(a.evidence_json)='ARRAY'
              AND JSON_CONTAINS(a.evidence_json,JSON_QUOTE(b.id))
            ORDER BY CASE n.kind WHEN 'book' THEN 0 WHEN 'chapter' THEN 1 WHEN 'section' THEN 2 ELSE 3 END,n.id
            LIMIT ?"#, (book,book,book,book,approval,(remaining+1) as u64))
            .map_err(|e| e.to_string())?;
        Ok(rows)
    }
}


#[cfg(test)]
mod opt08_2_mysql_integration {
    use super::*;
    use crate::deputy::{kb_graph, run_kb_cycle, CycleApproval};

    struct TestFixture<'a> {
        db: &'a Mysql,
        book_id: String,
        chapter_id: String,
        section_id: String,
        chunk_id: String,
        approval_id: String,
        book_created: bool,
        approval_created: bool,
    }

    impl<'a> TestFixture<'a> {
        fn new(db: &'a Mysql) -> Self {
            Self { db, book_id: simple_uuid(), chapter_id: simple_uuid(),
                section_id: simple_uuid(), chunk_id: simple_uuid(),
                approval_id: simple_uuid(), book_created: false, approval_created: false }
        }

        fn seed(&mut self) -> Result<(), String> {
            let mut conn = self.db.conn()?;
            conn.exec_drop(
                "INSERT INTO knowledge_books (id,title,status,total_chunks,indexed_at,updated_at)
                 VALUES (?,?,'indexed',1,CURRENT_TIMESTAMP - INTERVAL 10 MINUTE,CURRENT_TIMESTAMP - INTERVAL 10 MINUTE)",
                (&self.book_id,"OPT-08.2 TEMPORARY TEST BOOK")).map_err(|e| e.to_string())?;
            self.book_created = true;
            conn.exec_drop("INSERT INTO knowledge_chapters (id,book_id,chapter_index,title) VALUES (?,?,1,?)",
                (&self.chapter_id,&self.book_id,"Temporary chapter")).map_err(|e| e.to_string())?;
            conn.exec_drop("INSERT INTO knowledge_sections (id,chapter_id,section_index,title) VALUES (?,?,1,?)",
                (&self.section_id,&self.chapter_id,"Temporary section")).map_err(|e| e.to_string())?;
            conn.exec_drop("INSERT INTO knowledge_chunks (id,book_id,chapter_id,section_id,chunk_index,page_number,text,token_count) VALUES (?,?,?,?,1,1,?,8)",
                (&self.chunk_id,&self.book_id,&self.chapter_id,&self.section_id,"Synthetic evidence for OPT-08.2 integration.")).map_err(|e| e.to_string())?;
            conn.exec_drop("INSERT INTO fast_aq_entries (id,question,answer,language,status,evidence_json) VALUES (?,?,?,'en','draft',JSON_ARRAY(?))",
                (&self.approval_id,format!("OPT-08.2 TEST {}",self.approval_id),"Synthetic test answer",&self.book_id)).map_err(|e| e.to_string())?;
            self.approval_created = true;
            Ok(())
        }

        fn cleanup(&mut self) -> Result<(), String> {
            let mut errors = Vec::new();
            if self.approval_created {
                match self.db.conn().and_then(|mut c| c.exec_drop(
                    "DELETE FROM fast_aq_entries WHERE id=?",(&self.approval_id,)).map_err(|e| e.to_string())) {
                    Ok(()) => self.approval_created = false,
                    Err(e) => errors.push(e),
                }
            }
            if self.book_created {
                match self.db.delete_book(&self.book_id) {
                    Ok(()) => self.book_created = false,
                    Err(e) => errors.push(e),
                }
            }
            if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
        }

        fn verify_cleanup(&self) -> Result<(), String> {
            let mut conn = self.db.conn()?;
            for (table, query, id) in [
                ("knowledge_books","SELECT COUNT(*) FROM knowledge_books WHERE id=?",&self.book_id),
                ("knowledge_chapters","SELECT COUNT(*) FROM knowledge_chapters WHERE id=?",&self.chapter_id),
                ("knowledge_sections","SELECT COUNT(*) FROM knowledge_sections WHERE id=?",&self.section_id),
                ("knowledge_chunks","SELECT COUNT(*) FROM knowledge_chunks WHERE id=?",&self.chunk_id),
                ("fast_aq_entries","SELECT COUNT(*) FROM fast_aq_entries WHERE id=?",&self.approval_id),
            ] {
                let count: Option<u64> = conn.exec_first(query,(id,)).map_err(|e| e.to_string())?;
                if count != Some(0) { return Err(format!("Cleanup verification failed: {} / {}",table,id)); }
                println!("[CLEANUP PASS] {}",table);
            }
            Ok(())
        }
    }

    impl Drop for TestFixture<'_> {
        fn drop(&mut self) {
            if let Err(e) = self.cleanup() {
                eprintln!("[OPT-08.2 CLEANUP ERROR] {}; book_id={}; approval_id={}",e,self.book_id,self.approval_id);
            }
        }
    }

    #[test]
    #[ignore = "Requires live MySQL and temporary database writes; run alone"]
    fn opt08_2_live_mysql_deputy_kb_cycle() {
        let db = Mysql::new().expect("MySQL connection failed");
        // Existing schema required: do not mutate schema or shared settings.
        let mut fixture = TestFixture::new(&db);
        println!("[OPT-08.2] book_id={}",fixture.book_id);
        println!("[OPT-08.2] approval_id={}",fixture.approval_id);
        println!("[OPT-08.2] chapter_id={}",fixture.chapter_id);
        println!("[OPT-08.2] section_id={}",fixture.section_id);
        println!("[OPT-08.2] chunk_id={}",fixture.chunk_id);
        fixture.seed().expect("Fixture creation failed");

        let approval = CycleApproval { teacher_authorized: true, kb_evidence_verified: true,
            validation_approved: true, experiment_approved: true };
        let status = || crate::json::Json::parse(&crate::kernel::evidence::status_json()).unwrap();
        let initial = status();
        let generation = initial.get_u64("snapshot_generation").unwrap();
        let policy = initial.get_u64("policy_version").unwrap();
        let rows = || db.deputy_kb_rows(&fixture.book_id,&fixture.approval_id).expect("KB query failed");
        let cycle = |a: &CycleApproval| run_kb_cycle(&db,a,generation,&fixture.book_id,&fixture.approval_id,16);

        assert!(rows().is_empty());
        assert!(cycle(&approval).is_err());
        println!("[PASS] Unapproved book rejected");

        {
            let mut conn = db.conn().unwrap();
            conn.exec_drop("UPDATE fast_aq_entries SET status='approved',approved_by='OPT-08.2-TEST',approved_at=CURRENT_TIMESTAMP WHERE id=?",
                (&fixture.approval_id,)).unwrap();
            conn.exec_drop("UPDATE knowledge_books b JOIN fast_aq_entries a ON a.id=? SET b.updated_at=a.approved_at WHERE b.id=?",
                (&fixture.approval_id,&fixture.book_id)).unwrap();
            assert!(rows().is_empty());
            assert!(cycle(&approval).is_err());
            conn.exec_drop("UPDATE knowledge_books b JOIN fast_aq_entries a ON a.id=? SET b.updated_at=a.approved_at + INTERVAL 1 SECOND WHERE b.id=?",
                (&fixture.approval_id,&fixture.book_id)).unwrap();
            assert!(rows().is_empty());
            assert!(cycle(&approval).is_err());
            println!("[PASS] Stale approval rejected (equal and newer timestamps)");
            conn.exec_drop("UPDATE knowledge_books b JOIN fast_aq_entries a ON a.id=? SET b.updated_at=a.approved_at - INTERVAL 10 MINUTE,b.indexed_at=a.approved_at - INTERVAL 10 MINUTE WHERE b.id=?",
                (&fixture.approval_id,&fixture.book_id)).unwrap();
        }
        let extracted = rows();
        assert_eq!(extracted.len(),4);
        for (row,(kind,id)) in extracted.iter().zip([
            ("book",&fixture.book_id),("chapter",&fixture.chapter_id),
            ("section",&fixture.section_id),("chunk",&fixture.chunk_id)]) {
            assert_eq!(row.0,kind);
            assert_eq!(&row.1,id);
        }
        assert_eq!(extracted[3].4.len(),64);
        let (names,edges) = kb_graph(&fixture.book_id,&extracted).unwrap();
        assert_eq!(names.len(),4);
        assert_eq!(edges,vec![(0,1),(1,2),(2,3)]);
        assert!(names.iter().all(|n| n.len()==128 &&
            crate::kernel::evidence::identity::EvidenceIdentity::from_hex(n).is_ok()));
        println!("[PASS] Real MySQL hierarchy and cryptographic identities");

        let denied = CycleApproval { teacher_authorized: true, kb_evidence_verified: false,
            validation_approved: true, experiment_approved: true };
        assert!(cycle(&denied).is_err());
        assert_eq!(status().get_u64("snapshot_generation"),Some(generation));
        let started = std::time::Instant::now();
        let report = cycle(&approval).expect("Live MySQL Deputy KB cycle failed");
        assert_eq!(report.experiment.snapshot_generation,generation+1);
        assert_eq!(report.experiment.base_policy_version,policy);
        assert_eq!(report.experiment.attempts,2);
        assert_eq!(report.experiment.budget_denials,0);
        println!("[PASS] Live Deputy KB cycle; publication={} us; experiment={} us; total={} us",
            report.publication_us,report.experiment_us,started.elapsed().as_micros());
        let after = status();
        assert_eq!(after.get_bool("snapshot_ready"),Some(true));
        assert_eq!(after.get_u64("snapshot_generation"),Some(generation+1));
        assert_eq!(after.get_u64("snapshot_nodes"),Some(4));
        assert_eq!(after.get_u64("snapshot_edges"),Some(3));
        assert_eq!(after.get_u64("policy_version"),Some(policy));
        assert_eq!(after.get_bool("live_routing"),Some(false));
        let deputy = crate::json::Json::parse(&crate::deputy::settings_json(None)).unwrap();
        let settings = deputy.get("settings").unwrap();
        assert_eq!(settings.get_bool("automatic_learning"),Some(false));
        assert_eq!(settings.get_bool("weight_training"),Some(false));
        fixture.cleanup().expect("Explicit cleanup failed");
        fixture.verify_cleanup().expect("Database cleanup verification failed");
        println!("[OPT-08.2] ALL CONTRACT CHECKS PASSED");
    }
    #[test]
    #[ignore = "Requires live MySQL and temporary database writes; run alone"]
    fn opt08_4_live_mysql_deputy_kb_multi_cycle() {
        use crate::deputy::run_kb_multi_cycle;
        let db = Mysql::new().expect("MySQL connection failed");
        let mut a = TestFixture::new(&db);
        let mut b = TestFixture::new(&db);
        for f in [&a,&b] {
            println!("[OPT-08.4] book_id={} approval_id={} chapter_id={} section_id={} chunk_id={}",
                f.book_id,f.approval_id,f.chapter_id,f.section_id,f.chunk_id);
        }
        a.seed().unwrap();
        b.seed().unwrap();
        let approval = CycleApproval { teacher_authorized:true,kb_evidence_verified:true,
            validation_approved:true,experiment_approved:true };
        let status = || crate::json::Json::parse(&crate::kernel::evidence::status_json()).unwrap();
        let generation = status().get_u64("snapshot_generation").unwrap();
        let policy = status().get_u64("policy_version").unwrap();
        let selections = [(a.book_id.as_str(),a.approval_id.as_str()),(b.book_id.as_str(),b.approval_id.as_str())];
        let approve = |f: &TestFixture<'_>| {
            db.conn().unwrap().exec_drop(
                "UPDATE fast_aq_entries SET status='approved',approved_by='OPT-08.4-TEST',approved_at=CURRENT_TIMESTAMP WHERE id=?",
                (&f.approval_id,)).unwrap();
        };
        approve(&a);
        assert!(db.deputy_kb_rows_multi(&selections).is_err());
        assert!(run_kb_multi_cycle(&db,&approval,generation,&selections,16).is_err());
        assert_eq!(status().get_u64("snapshot_generation"),Some(generation));
        approve(&b);
        let swapped = [(a.book_id.as_str(),b.approval_id.as_str()),(b.book_id.as_str(),a.approval_id.as_str())];
        assert!(db.deputy_kb_rows_multi(&swapped).is_err());
        let batches = db.deputy_kb_rows_multi(&selections).unwrap();
        assert_eq!(batches.len(),2);
        for ((book,rows),f) in batches.iter().zip([&a,&b]) {
            assert_eq!(book,&f.book_id);
            assert_eq!(rows.len(),4);
            let (names,edges) = kb_graph(book,rows).unwrap();
            assert_eq!(names.len(),4);
            assert_eq!(edges,vec![(0,1),(1,2),(2,3)]);
        }
        let report = run_kb_multi_cycle(&db,&approval,generation,&selections,16).unwrap();
        assert_eq!(report.experiment.snapshot_generation,generation+1);
        assert_eq!(report.experiment.base_policy_version,policy);
        assert_eq!(report.experiment.attempts,4);
        assert_eq!(report.experiment.budget_denials,0);
        let after = status();
        assert_eq!(after.get_u64("snapshot_nodes"),Some(8));
        assert_eq!(after.get_u64("snapshot_edges"),Some(6));
        assert_eq!(after.get_u64("policy_version"),Some(policy));
        assert_eq!(after.get_bool("live_routing"),Some(false));
        println!("[PASS] Two-book cycle; publication={} us; experiment={} us",report.publication_us,report.experiment_us);
        // Both guards retain independent cleanup ownership on failure.
        a.cleanup().unwrap();
        b.cleanup().unwrap();
        a.verify_cleanup().unwrap();
        b.verify_cleanup().unwrap();
        println!("[OPT-08.4] ALL CONTRACT CHECKS PASSED");
    }
    #[test]
    #[ignore = "Requires live MySQL and temporary database writes; run alone"]
    fn opt09_6_live_mysql_typed_synthesis() {
        use crate::deputy::typed_synthesis::{synthesize_kb_multi_claim,typed_synthesis_report_json};
        use crate::kernel::evidence::typed_synthesis::{ClaimStatus,Relation};
        let db=Mysql::new().unwrap();
        let mut a=TestFixture::new(&db);
        let mut b=TestFixture::new(&db);
        let va=simple_uuid();
        let vb=simple_uuid();
        println!("[OPT-09.6] books={},{} approvals={},{} vectors={},{}",a.book_id,b.book_id,a.approval_id,b.approval_id,va,vb);
        a.seed().unwrap();
        b.seed().unwrap();
        for (f,vid,values) in [(&a,&va,[1f32,0f32]),(&b,&vb,[4f32,1f32])] {
            let mut c=db.conn().unwrap();
            let answer="Synthetic OPT-09.6 exact approved answer";
            c.exec_drop("UPDATE knowledge_chunks SET text=? WHERE id=?",(answer,&f.chunk_id)).unwrap();
            let bytes:Vec<u8>=values.iter().flat_map(|v|v.to_le_bytes()).collect();
            c.exec_drop("INSERT INTO knowledge_vectors (id,chunk_id,vector,dim,dtype,model_id,model_version) VALUES (?,?,?,2,'float32','opt09-test','1')",
                (vid,&f.chunk_id,bytes)).unwrap();
            c.exec_drop("UPDATE knowledge_books SET content_hash=?,total_vectors=1,updated_at=CURRENT_TIMESTAMP - INTERVAL 10 MINUTE WHERE id=?",
                ("a".repeat(64),&f.book_id)).unwrap();
            c.exec_drop("UPDATE fast_aq_entries SET answer=?,status='approved',approved_by='OPT-09.6-TEST',approved_at=CURRENT_TIMESTAMP WHERE id=?",
                (answer,&f.approval_id)).unwrap();
        }
        let approval=CycleApproval{teacher_authorized:true,kb_evidence_verified:true,validation_approved:true,experiment_approved:true};
        let selections=[(a.book_id.as_str(),a.approval_id.as_str()),(b.book_id.as_str(),b.approval_id.as_str())];
        let g=synthesize_kb_multi_claim(&db,&approval,&selections,900000,&[]).unwrap();
        assert_eq!(g.summary().books,2);
        assert_eq!(g.summary().evidence,2);
        assert_eq!(g.semantic.iter().filter(|e|e.kind==Relation::RelatedTo).count(),2);
        let r=g.analyze_claims();
        assert_eq!(r.len(),1);
        assert_eq!(r[0].supporting_books,2);
        assert_eq!(r[0].supporting_evidence,2);
        assert_eq!(r[0].status,ClaimStatus::Uncontested);
        assert_eq!(r[0].direct_contradictions+r[0].evidence_contradictions,0);
        let json=typed_synthesis_report_json(&g).unwrap();
        assert_eq!(crate::json::Json::parse(&json).unwrap().get_bool("automatic_learning"),Some(false));
        let live=crate::deputy::run_typed_synthesis_cycle(&db,&approval,&selections,900000).unwrap();
        assert!(crate::json::Json::parse(&live).unwrap().get("persisted_skill_library").is_some());
        println!("[PASS] {}",json);
        a.cleanup().unwrap(); b.cleanup().unwrap();
        a.verify_cleanup().unwrap(); b.verify_cleanup().unwrap();
        for id in [&va,&vb] {
            let count:Option<u64>=db.conn().unwrap().exec_first("SELECT COUNT(*) FROM knowledge_vectors WHERE id=?",(id,)).unwrap();
            assert_eq!(count,Some(0));
        }
        println!("[CLEANUP PASS] knowledge_vectors (both books)");
    }

}

impl Mysql {
    /// Each book requires its own explicit approval reference. Reads are bounded
    /// cumulatively; each statement has its own database snapshot.
    pub(crate) fn deputy_kb_rows_multi(&self, selections: &[(&str,&str)])
        -> Result<Vec<(String,Vec<crate::deputy::KbRow>)>, String> {
        use crate::kernel::evidence::live_snapshot::{MAX_NODES, MAX_EDGES};
        crate::deputy::validate_kb_selections(selections).map_err(str::to_owned)?;
        let mut remaining = MAX_NODES;
        let mut edges = 0usize;
        let mut batches = Vec::with_capacity(selections.len());
        for &(book,approval) in selections {
            let rows = self.deputy_kb_rows_bounded(book,approval,remaining)?;
            if rows.is_empty() || rows.len()>remaining {
                return Err("KB batch ineligible or exceeds node budget".into());
            }
            edges = edges.checked_add(rows.len()-1).ok_or("KB edge overflow")?;
            if edges>MAX_EDGES { return Err("KB edge budget".into()); }
            remaining -= rows.len();
            batches.push((book.to_owned(),rows));
        }
        Ok(batches)
    }
}

impl Mysql {
    /// Single statement snapshot. Only a current single-book approved answer
    /// can license an exact extractive claim. No vector blob above 16 KiB is returned.
    pub(crate) fn deputy_typed_sources(&self, book: &str, approval: &str)
        -> Result<(String,String,Vec<crate::kernel::evidence::typed_synthesis::Source>),String> {
        use crate::kernel::evidence::typed_synthesis::{Source,MAX_SOURCES};
        type Row = (String,String,String,String,Option<Vec<u8>>,i32,String,String,u8);
        let rows: Vec<Row> = self.conn()?.exec(
            r#"SELECT COALESCE(b.content_hash,''),SHA2(a.answer,256),k.id,SHA2(k.text,256),
                CASE WHEN OCTET_LENGTH(v.vector)<=16384 THEN v.vector ELSE NULL END,
                v.dim,COALESCE(v.model_id,''),COALESCE(v.model_version,''),
                IF(BINARY k.text=BINARY a.answer,1,0)
            FROM knowledge_books b JOIN knowledge_chunks k ON k.book_id=b.id
            JOIN knowledge_vectors v ON v.chunk_id=k.id
            JOIN fast_aq_entries a ON a.id=?
            WHERE b.id=? AND b.is_active=TRUE AND b.status='indexed' AND b.indexed_at IS NOT NULL
              AND a.status='approved' AND a.approved_at IS NOT NULL
              AND a.approved_by IS NOT NULL AND TRIM(a.approved_by)<>''
              AND b.updated_at<a.approved_at AND b.indexed_at<a.approved_at
              AND JSON_TYPE(a.evidence_json)='ARRAY' AND JSON_LENGTH(a.evidence_json)=1
              AND JSON_CONTAINS(a.evidence_json,JSON_QUOTE(b.id))
              AND v.dtype='float32'
            ORDER BY k.id,v.id LIMIT ?"#,(approval,book,(MAX_SOURCES+1) as u64))
            .map_err(|e|e.to_string())?;
        if rows.is_empty() || rows.len()>MAX_SOURCES { return Err("typed source count bounds".into()); }
        let book_digest=rows[0].0.clone();
        let answer_digest=rows[0].1.clone();
        let mut sources=Vec::with_capacity(rows.len());
        for (bd,ad,chunk,digest,vector,dim,model,version,exact) in rows {
            if bd!=book_digest || ad!=answer_digest { return Err("inconsistent typed source".into()); }
            sources.push(Source{chunk,digest,vector:vector.ok_or("vector byte bounds")?,
                dim:usize::try_from(dim).map_err(|_|"invalid vector dimension")?,model,version,exact_answer:exact==1});
        }
        Ok((book_digest,answer_digest,sources))
    }
}

 // OPT-12.1: internal persistence only; no HTTP or execution path.
use crate::deputy::CycleApproval;
use crate::kernel::evidence::{
    identity::EvidenceIdentity,
    experience_distillation::{DistilledExperience,ExperienceVerdict},
    skill_synthesis::{TeacherCalibration,DistilledSkill},
    skill_composition::CrossBookDiscovery,
};
use std::collections::{BTreeMap,HashMap,HashSet};
const DEPUTY_BATCH_MAX:usize=1024;
const DEPUTY_LOAD_MAX:usize=4096;
type TeacherCounts=(u64,u64,u64);
fn deputy_reliability(s:u64,c:u64,u:u64)->u32 {
    // Widen to avoid overflow across a long-lived history.
    (1_000_000u128*(s as u128+1)/(s as u128+3*c as u128+u as u128+4)) as u32
}
fn deputy_field(s:&str,max:usize)->bool {
    !s.is_empty() && s.trim()==s && s.chars().count()<=max && !s.chars().any(char::is_control)
}
fn deputy_ids(ids:&[EvidenceIdentity])->bool {
    !ids.is_empty() && ids.len()<=DEPUTY_BATCH_MAX && ids.windows(2).all(|w|w[0].as_bytes()<w[1].as_bytes())
}
fn deputy_id_json(ids:&[EvidenceIdentity])->String {
    format!("[{}]",ids.iter().map(|x|format!("\"{}\"",x.to_hex())).collect::<Vec<_>>().join(","))
}
fn deputy_parse_ids(s:&str)->Result<Vec<EvidenceIdentity>,String>{
    // Canonical flat JSON only; do not recurse through untrusted nested JSON.
    if s.len()>131*DEPUTY_BATCH_MAX+2 {return Err("stored ID list budget".into());}
    let body=s.strip_prefix('[').and_then(|x|x.strip_suffix(']')).ok_or("invalid ID array")?;
    let ids:Vec<_>=body.split(',').map(|x| {
        let hex=x.strip_prefix('"').and_then(|x|x.strip_suffix('"')).ok_or("invalid ID item")?;
        EvidenceIdentity::from_hex(hex)
    }).collect::<Result<_,_>>()?;
    if !deputy_ids(&ids)||deputy_id_json(&ids)!=s{return Err("noncanonical stored ID array".into());}
    Ok(ids)
}
fn stored_skill_valid(s:&DistilledSkill)->bool {
    if !deputy_ids(&s.required_premises)||!deputy_ids(&s.supporting_experiences)||s.required_premises.contains(&s.target_claim)||
        s.skill_confidence_ppm>1_000_000||s.min_supporting_books==0||s.min_supporting_books>1024||s.depth==0||s.depth>16{return false;}
    true
}
fn deputy_skill_valid(s:&DistilledSkill)->bool {
    if !stored_skill_valid(s){return false;}
    let mut encoded=format!("{}:",s.required_premises.len());
    for x in &s.required_premises {encoded.push_str(&x.to_hex());}
    encoded.push_str(&format!("{}:",s.supporting_experiences.len()));
    for x in &s.supporting_experiences {encoded.push_str(&x.to_hex());}
    EvidenceIdentity::derive("distilled-skill-v1",&s.target_claim.to_hex(),&encoded)==s.skill_id
}
fn validate_distillation_batch<'a>(approval:&CycleApproval,experiences:&'a [DistilledExperience],skills:&[DistilledSkill],discoveries:&[CrossBookDiscovery])
    ->Result<BTreeMap<(&'a str,&'a str),TeacherCounts>,String>{
    if !approval.is_approved(){return Err("distillation persistence not approved".into());}
    if experiences.len()>DEPUTY_BATCH_MAX||skills.len()>DEPUTY_BATCH_MAX||discoveries.len()>DEPUTY_BATCH_MAX{return Err("distillation batch budget".into());}
    let mut counts=BTreeMap::new();let mut by_id=HashMap::new();let mut blocked=HashSet::new();
    for e in experiences {
        if !deputy_field(&e.teacher_model,191)||!deputy_field(&e.teacher_version,128)||!deputy_field(&e.trace_id,256)||
            e.depth==0||e.depth>16||e.min_supporting_books>1024||e.root_evidence>1024||e.contested_ancestors>1024||
            e.confidence_ppm>1_000_000||by_id.insert(e.experience_id,e).is_some(){return Err("invalid persisted experience".into());}
        let c=counts.entry((e.teacher_model.as_str(),e.teacher_version.as_str())).or_insert((0,0,0));
        match e.verdict {
            ExperienceVerdict::Distilled=>{if e.contested_ancestors!=0||e.confidence_ppm==0||e.min_supporting_books==0||e.root_evidence==0{return Err("invalid distilled experience".into());} c.0+=1;}
            ExperienceVerdict::QuarantinedContested=>{if e.confidence_ppm!=0{return Err("invalid quarantined score".into());}c.1+=1;blocked.insert(e.target_claim);}
            ExperienceVerdict::RejectedUnsupported=>{if e.confidence_ppm!=0||e.contested_ancestors!=0{return Err("invalid unsupported score".into());}c.2+=1;blocked.insert(e.target_claim);}
        }
    }
    let mut seen=HashSet::new();
    for s in skills {
        if !deputy_skill_valid(s)||!seen.insert(s.skill_id)||blocked.contains(&s.target_claim){return Err("invalid persisted skill".into());}
        for id in &s.supporting_experiences {
            let e=by_id.get(id).ok_or("skill requires same-batch experience")?;
            if e.verdict!=ExperienceVerdict::Distilled||e.target_claim!=s.target_claim||s.skill_confidence_ppm>e.confidence_ppm||s.min_supporting_books>e.min_supporting_books||s.depth<e.depth{return Err("invalid skill support".into());}
        }
    }
    seen.clear();
    for r in discoveries {
        if !deputy_field(&r.book_a,255)||!deputy_field(&r.book_b,255)||r.book_a.eq_ignore_ascii_case(&r.book_b)||
            r.claim_a==r.claim_b||r.evidence_a.as_bytes()>=r.evidence_b.as_bytes()||r.similarity_billionths>1_000_000_000||
            r.discovery_score_ppm as u64>r.similarity_billionths/1000||blocked.contains(&r.claim_a)||blocked.contains(&r.claim_b)||
            !seen.insert(r.discovery_id)||r.discovery_id!=EvidenceIdentity::derive("cross-book-discovery-v1",&r.evidence_a.to_hex(),&r.evidence_b.to_hex()){
            return Err("invalid persisted discovery".into());
        }
    }
    Ok(counts)
}
impl Mysql {
    /// Strict append-only batch. Duplicate primary keys fail the entire transaction.
    /// Calibration rows are locked in canonical teacher order before updating.
    pub(crate) fn persist_governed_distillation_batch(&self,approval:&CycleApproval,experiences:&[DistilledExperience],
        skills:&[DistilledSkill],discoveries:&[CrossBookDiscovery])->Result<(),String>{
        self.persist_distillation_with_sources(approval,experiences,skills,discoveries,&[])
    }
    pub(crate) fn persist_distillation_with_sources(&self,approval:&CycleApproval,experiences:&[DistilledExperience],
        skills:&[DistilledSkill],discoveries:&[CrossBookDiscovery],sources:&[(EvidenceIdentity,Vec<String>)])->Result<(),String>{
        let counts=validate_distillation_batch(approval,experiences,skills,discoveries)?;
        let mut source_map=HashMap::new();
        for (id,books) in sources {
            if !experiences.iter().any(|e|e.experience_id==*id)||!valid_source_books(books)||books.is_empty()||source_map.insert(*id,books).is_some(){return Err("invalid source mapping".into());}
        }
        let mut conn=self.conn()?;
        let mut tx=conn.start_transaction(mysql::TxOpts::default()).map_err(|e|e.to_string())?;
        for ((model,version),(s,c,u)) in counts {
            tx.exec_drop("INSERT INTO deputy_teacher_calibrations (teacher_model,teacher_version,distilled_count,contested_count,unsupported_count,reliability_ppm) VALUES (?,?,0,0,0,250000) ON DUPLICATE KEY UPDATE reliability_ppm=reliability_ppm",(model,version)).map_err(|e|e.to_string())?;
            let old:TeacherCounts=tx.exec_first("SELECT distilled_count,contested_count,unsupported_count FROM deputy_teacher_calibrations WHERE teacher_model=? AND teacher_version=? FOR UPDATE",(model,version)).map_err(|e|e.to_string())?.ok_or("missing calibration row")?;
            let s=old.0.checked_add(s).ok_or("calibration count overflow")?;
            let c=old.1.checked_add(c).ok_or("calibration count overflow")?;
            let u=old.2.checked_add(u).ok_or("calibration count overflow")?;
            tx.exec_drop("UPDATE deputy_teacher_calibrations SET distilled_count=?,contested_count=?,unsupported_count=?,reliability_ppm=? WHERE teacher_model=? AND teacher_version=?",(s,c,u,deputy_reliability(s,c,u),model,version)).map_err(|e|e.to_string())?;
        }
        for e in experiences {
            // Positional Params avoids tuple arity limits.
            let values:Vec<mysql::Value>=vec![e.experience_id.to_hex().into(),e.target_claim.to_hex().into(),e.derivation_digest.to_hex().into(),e.verdict.label().into(),e.confidence_ppm.into(),(e.depth as u64).into(),(e.min_supporting_books as u64).into(),(e.root_evidence as u64).into(),(e.contested_ancestors as u64).into(),e.teacher_model.clone().into(),e.teacher_version.clone().into(),e.trace_id.clone().into()];
            tx.exec_drop("INSERT INTO deputy_distilled_experiences (experience_id,target_claim,derivation_digest,verdict,confidence_ppm,depth,min_supporting_books,root_evidence,contested_ancestors,teacher_model,teacher_version,trace_id) VALUES (?,?,?,?,?,?,?,?,?,?,?,?)",mysql::Params::Positional(values)).map_err(|e|e.to_string())?;
        }
        for s in skills {
            let mut books=Vec::new();
            let mut complete=true;
            for id in &s.supporting_experiences {
                if let Some(b)=source_map.get(id){books.extend(b.iter().cloned());}else{complete=false;}
            }
            books.sort();books.dedup();
            if !valid_source_books(&books){return Err("source book budget".into());}
            merge_persisted_skill(&mut tx,s,&books,complete)?;
        }
        for r in discoveries {
            tx.exec_drop("INSERT INTO deputy_cross_book_discoveries (discovery_id,book_a,book_b,evidence_a,evidence_b,claim_a,claim_b,similarity_billionths,discovery_score_ppm,review_status) VALUES (?,?,?,?,?,?,?,?,?,'hypothesis_pending_approval')",
                (r.discovery_id.to_hex(),&r.book_a,&r.book_b,r.evidence_a.to_hex(),r.evidence_b.to_hex(),r.claim_a.to_hex(),r.claim_b.to_hex(),r.similarity_billionths,r.discovery_score_ppm)).map_err(|e|e.to_string())?;
        }
        tx.commit().map_err(|e|e.to_string())
    }
    pub(crate) fn load_teacher_calibrations(&self)->Result<Vec<TeacherCalibration>,String>{
        let rows:Vec<(String,String,u64,u64,u64,u32)>=self.conn()?.exec("SELECT teacher_model,teacher_version,distilled_count,contested_count,unsupported_count,reliability_ppm FROM deputy_teacher_calibrations ORDER BY reliability_ppm DESC,teacher_model,teacher_version LIMIT ?",((DEPUTY_LOAD_MAX+1) as u64,)).map_err(|e|e.to_string())?;
        if rows.len()>DEPUTY_LOAD_MAX{return Err("calibration load budget".into());}
        let mut out=Vec::new();
        for (m,v,s,c,u,r) in rows {
            if !deputy_field(&m,191)||!deputy_field(&v,128)||r!=deputy_reliability(s,c,u){return Err("invalid stored calibration".into());}
            out.push(TeacherCalibration{teacher_model:m,teacher_version:v,distilled_count:usize::try_from(s).map_err(|_|"count overflow")?,contested_count:usize::try_from(c).map_err(|_|"count overflow")?,unsupported_count:usize::try_from(u).map_err(|_|"count overflow")?,reliability_ppm:r});
        }
        out.sort_unstable_by(|a,b|b.reliability_ppm.cmp(&a.reliability_ppm).then_with(||a.teacher_model.cmp(&b.teacher_model)).then_with(||a.teacher_version.cmp(&b.teacher_version)));
        Ok(out)
    }
    pub(crate) fn load_governed_skills(&self,include_inactive:bool)->Result<Vec<DistilledSkill>,String>{
        type SkillRow=(String,String,Option<String>,Option<String>,u32,u32,u32);
        let rows:Vec<SkillRow>=self.conn()?.exec("SELECT skill_id,target_claim,CASE WHEN OCTET_LENGTH(required_premises_json)<=134146 THEN required_premises_json ELSE NULL END,CASE WHEN OCTET_LENGTH(supporting_experiences_json)<=134146 THEN supporting_experiences_json ELSE NULL END,skill_confidence_ppm,min_supporting_books,depth FROM deputy_distilled_skills WHERE (? OR active=1) ORDER BY skill_confidence_ppm DESC,skill_id LIMIT ?",(include_inactive,(DEPUTY_LOAD_MAX+1) as u64)).map_err(|e|e.to_string())?;
        if rows.len()>DEPUTY_LOAD_MAX{return Err("skill load budget".into());}
        let mut out=Vec::new();
        for (id,target,p,e,c,b,d) in rows {
            let s=DistilledSkill{skill_id:EvidenceIdentity::from_hex(&id)?,target_claim:EvidenceIdentity::from_hex(&target)?,required_premises:deputy_parse_ids(&p.ok_or("premise byte budget")?)?,supporting_experiences:deputy_parse_ids(&e.ok_or("experience byte budget")?)?,skill_confidence_ppm:c,min_supporting_books:b as usize,depth:d as usize};
            if !stored_skill_valid(&s){return Err("invalid stored skill".into());}
            out.push(s);
        }
        Ok(out)
    }
}
#[cfg(test)]
mod opt12_1_tests {
    use super::*;
    use crate::kernel::evidence::skill_synthesis::{tests::fixture,synthesize_governed_skills};
    fn approval(ok:bool)->CycleApproval{CycleApproval{teacher_authorized:ok,kb_evidence_verified:ok,validation_approved:ok,experiment_approved:ok}}
    #[test]
    fn opt12_1_persistence_validation(){
        let (mut e,p)=fixture(1,ExperienceVerdict::Distilled);
        let (_,skills)=synthesize_governed_skills(std::slice::from_ref(&e),&[p]).unwrap();
        assert!(validate_distillation_batch(&approval(false),std::slice::from_ref(&e),&skills,&[]).is_err());
        assert!(validate_distillation_batch(&approval(true),std::slice::from_ref(&e),&skills,&[]).is_ok());
        e.confidence_ppm=1_000_001;
        assert!(validate_distillation_batch(&approval(true),&[e],&skills,&[]).is_err());
        assert_eq!(deputy_reliability(1,1,0),250000);
        assert_eq!(deputy_reliability(2,1,0),333333);
        assert!(deputy_parse_ids("[[]]").is_err());
    }
    struct Cleanup<'a>{db:&'a Mysql,model:String,experiences:Vec<String>,skills:Vec<String>,discoveries:Vec<String>}
    impl Cleanup<'_>{
        fn clean(&self)->Result<(),String>{
            let mut c=self.db.conn()?;
            let mut tx=c.start_transaction(mysql::TxOpts::default()).map_err(|e|e.to_string())?;
            for id in &self.skills{tx.exec_drop("DELETE FROM deputy_distilled_skills WHERE skill_id=?",(id,)).map_err(|e|e.to_string())?;}
            for id in &self.discoveries{tx.exec_drop("DELETE FROM deputy_cross_book_discoveries WHERE discovery_id=?",(id,)).map_err(|e|e.to_string())?;}
            for id in &self.experiences{tx.exec_drop("DELETE FROM deputy_distilled_experiences WHERE experience_id=?",(id,)).map_err(|e|e.to_string())?;}
            tx.exec_drop("DELETE FROM deputy_teacher_calibrations WHERE teacher_model=? AND teacher_version='1'",(&self.model,)).map_err(|e|e.to_string())?;
            tx.commit().map_err(|e|e.to_string())
        }
    }
    impl Drop for Cleanup<'_>{fn drop(&mut self){if let Err(e)=self.clean(){eprintln!("OPT-12.1 cleanup failed for {}: {}",self.model,e);}}}

    #[test]
    fn opt12_2_structure_and_lifecycle(){
        let a=EvidenceIdentity::derive("test","a","1");let b=EvidenceIdentity::derive("test","b","1");let c=EvidenceIdentity::derive("test","c","1");
        assert_eq!(structural_signature(&a,&[b,c]),structural_signature(&a,&[c,b]));
        assert_ne!(structural_signature(&a,&[b]),structural_signature(&a,&[c]));
        assert!(lifecycle_transition("pending_review","active"));
        assert!(!lifecycle_transition("invalidated_source_changed","active"));
        assert!(!lifecycle_transition("needs_review","active"));
        assert!(!lifecycle_transition("active","unknown"));
    }
    #[test]
    #[ignore = "Requires live MySQL and temporary database writes; run alone"]
    fn opt12_2_live_mysql_skill_lifecycle_and_dedup(){
        let db=Mysql::new().unwrap();db.init_schema().unwrap();db.init_schema().unwrap();
        let model=format!("opt12-test-{}",simple_uuid());let book=simple_uuid();
        let id=|s:&str|EvidenceIdentity::derive("opt12-2-test",&model,s);
        let make=|n:usize|{
            let (mut e,_)=fixture(n,ExperienceVerdict::Distilled);
            e.teacher_model=model.clone();e.experience_id=id(&n.to_string());e.target_claim=id("target");
            let p=id("premise");e.derivation_digest=EvidenceIdentity::derive("typed-derivation-v1",&e.target_claim.to_hex(),&p.to_hex());
            let mapping=(e.experience_id,vec![p]);(e,mapping)
        };
        let (a,p)=make(1);let (b,q)=make(2);
        let (_,sa)=synthesize_governed_skills(std::slice::from_ref(&a),&[p]).unwrap();
        let (_,sb)=synthesize_governed_skills(std::slice::from_ref(&b),&[q]).unwrap();
        let guard=Cleanup{db:&db,model:model.clone(),experiences:vec![a.experience_id.to_hex(),b.experience_id.to_hex()],skills:vec![sa[0].skill_id.to_hex(),sb[0].skill_id.to_hex()],discoveries:vec![]};
        let ok=approval(true);
        db.persist_distillation_with_sources(&ok,std::slice::from_ref(&a),&sa,&[],&[(a.experience_id,vec![book.clone()])]).unwrap();
        db.persist_distillation_with_sources(&ok,std::slice::from_ref(&b),&sb,&[],&[(b.experience_id,vec![book.clone()])]).unwrap();
        let skill=sa[0].skill_id;
        let rows=db.load_governed_skills(true).unwrap();
        let merged=rows.iter().find(|s|s.skill_id==skill).unwrap();
        assert_eq!(merged.supporting_experiences.len(),2);
        assert!(!rows.iter().any(|s|s.skill_id==sb[0].skill_id));
        assert!(db.transition_skill_lifecycle(&ok,&skill,"active").unwrap());
        for _ in 0..3{assert!(db.record_skill_runtime_outcome(&ok,&skill,false).unwrap());}
        let state=||db.load_skill_lifecycle().unwrap().into_iter().find(|s|s.skill_id==skill.to_hex()).unwrap();
        assert_eq!(state().lifecycle_state,"needs_review");assert_eq!(state().runtime_failure_count,3);
        assert_eq!(db.invalidate_skills_for_book(&ok,&book).unwrap(),1);
        assert_eq!(state().lifecycle_state,"invalidated_source_changed");
        assert!(db.transition_skill_lifecycle(&ok,&skill,"active").is_err());
        assert!(!db.load_governed_skills(false).unwrap().iter().any(|s|s.skill_id==skill));
        guard.clean().unwrap();
        assert!(!db.load_skill_lifecycle().unwrap().iter().any(|s|s.skill_id==skill.to_hex()));
        assert!(!db.load_teacher_calibrations().unwrap().iter().any(|c|c.teacher_model==model));
        for eid in &guard.experiences{let n:Option<u64>=db.conn().unwrap().exec_first("SELECT COUNT(*) FROM deputy_distilled_experiences WHERE experience_id=?",(eid,)).unwrap();assert_eq!(n,Some(0));}
        println!("[PASS] OPT-12.2 structural merge, lifecycle, feedback, invalidation; [CLEANUP PASS]");
    }
    #[test]
    #[ignore = "Requires live MySQL and temporary database writes; run alone"]
    fn opt12_3_live_mysql_book_hook_and_reverse_index(){
        let db=Mysql::new().unwrap();db.init_schema().unwrap();db.init_schema().unwrap();
        let model=format!("opt12-test-{}",simple_uuid());let book=simple_uuid();
        struct BookGuard<'a>{db:&'a Mysql,id:String}
        impl Drop for BookGuard<'_>{fn drop(&mut self){if let Err(e)=self.db.delete_book(&self.id){eprintln!("book cleanup failed: {}",e);}}}
        let book_guard=BookGuard{db:&db,id:book.clone()};
        db.conn().unwrap().exec_drop("INSERT INTO knowledge_books (id,title,status) VALUES (?,?,'uploaded')",(&book,"OPT-12.3 fixture")).unwrap();
        let id=|s:&str|EvidenceIdentity::derive("opt12-2-test",&model,s);
        let make=|n:usize|{
            let (mut e,_)=fixture(n,ExperienceVerdict::Distilled);
            e.teacher_model=model.clone();e.experience_id=id(&n.to_string());e.target_claim=id("target");
            let p=id("premise");e.derivation_digest=EvidenceIdentity::derive("typed-derivation-v1",&e.target_claim.to_hex(),&p.to_hex());
            let mapping=(e.experience_id,vec![p]);(e,mapping)
        };
        let (a,p)=make(1);let (b,q)=make(2);
        let (_,sa)=synthesize_governed_skills(std::slice::from_ref(&a),&[p]).unwrap();
        let (_,sb)=synthesize_governed_skills(std::slice::from_ref(&b),&[q]).unwrap();
        let guard=Cleanup{db:&db,model:model.clone(),experiences:vec![a.experience_id.to_hex(),b.experience_id.to_hex()],skills:vec![sa[0].skill_id.to_hex(),sb[0].skill_id.to_hex()],discoveries:vec![]};
        let ok=approval(true);
        db.persist_distillation_with_sources(&ok,std::slice::from_ref(&a),&sa,&[],&[(a.experience_id,vec![book.clone()])]).unwrap();
        db.persist_distillation_with_sources(&ok,std::slice::from_ref(&b),&sb,&[],&[(b.experience_id,vec![book.clone()])]).unwrap();
        let skill=sa[0].skill_id;
        let rows=db.load_governed_skills(true).unwrap();
        let merged=rows.iter().find(|s|s.skill_id==skill).unwrap();
        assert_eq!(merged.supporting_experiences.len(),2);
        assert!(!rows.iter().any(|s|s.skill_id==sb[0].skill_id));
        assert!(db.transition_skill_lifecycle(&ok,&skill,"active").unwrap());
        for _ in 0..3{assert!(db.record_skill_runtime_outcome(&ok,&skill,false).unwrap());}
        let state=||db.load_skill_lifecycle().unwrap().into_iter().find(|s|s.skill_id==skill.to_hex()).unwrap();
        assert_eq!(state().lifecycle_state,"needs_review");assert_eq!(state().runtime_failure_count,3);
        let n:Option<u64>=db.conn().unwrap().exec_first("SELECT COUNT(*) FROM deputy_skill_source_books WHERE book_id=? AND skill_id=?",(&book,skill.to_hex())).unwrap();
        assert_eq!(n,Some(1));
        assert!(db.set_book_active(&book,false).unwrap());
        assert_eq!(state().lifecycle_state,"invalidated_source_changed");
        assert!(db.transition_skill_lifecycle(&ok,&skill,"active").is_err());
        assert!(!db.load_governed_skills(false).unwrap().iter().any(|s|s.skill_id==skill));
        guard.clean().unwrap();
        assert!(!db.load_skill_lifecycle().unwrap().iter().any(|s|s.skill_id==skill.to_hex()));
        assert!(!db.load_teacher_calibrations().unwrap().iter().any(|c|c.teacher_model==model));
        for eid in &guard.experiences{let n:Option<u64>=db.conn().unwrap().exec_first("SELECT COUNT(*) FROM deputy_distilled_experiences WHERE experience_id=?",(eid,)).unwrap();assert_eq!(n,Some(0));}
        let n:Option<u64>=db.conn().unwrap().exec_first("SELECT COUNT(*) FROM deputy_skill_source_books WHERE book_id=?",(&book,)).unwrap();assert_eq!(n,Some(0));
        db.delete_book(&book).unwrap();assert!(db.get_book(&book).unwrap().is_none());drop(book_guard);
        println!("[PASS] OPT-12.3 reverse index and automatic book hook; [CLEANUP PASS]");
    }

    #[test]
    #[ignore = "Requires live MySQL and temporary database writes; run alone"]
    fn opt13_1_live_mysql_audit_and_selective_chunk_invalidation(){
        let db=Mysql::new().unwrap();db.init_schema().unwrap();db.init_schema().unwrap();
        let model=format!("opt13-test-{}",simple_uuid());let book=simple_uuid();
        let id=|s:&str|EvidenceIdentity::derive("opt13-test",&model,s);
        let mut experiences=Vec::new();let mut skills=Vec::new();
        for n in 1..=3{
            let (mut e,_)=fixture(n,ExperienceVerdict::Distilled);
            e.teacher_model=model.clone();e.experience_id=id(&format!("e{}",n));e.target_claim=id(&format!("t{}",n));
            let p=id(&format!("p{}",n));e.derivation_digest=EvidenceIdentity::derive("typed-derivation-v1",&e.target_claim.to_hex(),&p.to_hex());
            let (_,mut ss)=synthesize_governed_skills(std::slice::from_ref(&e),&[(e.experience_id,vec![p])]).unwrap();
            skills.append(&mut ss);experiences.push(e);
        }
        struct AuditGuard<'a>{db:&'a Mysql,book:String,ids:Vec<String>}
        impl Drop for AuditGuard<'_>{fn drop(&mut self){if let Ok(mut c)=self.db.conn(){for id in &self.ids{let _=c.exec_drop("DELETE FROM deputy_skill_audit_events WHERE skill_id=?",(id,));}let _=c.exec_drop("DELETE FROM knowledge_books WHERE id=?",(&self.book,));}}}
        let audit=AuditGuard{db:&db,book:book.clone(),ids:skills.iter().map(|s|s.skill_id.to_hex()).collect()};
        let guard=Cleanup{db:&db,model:model.clone(),experiences:experiences.iter().map(|e|e.experience_id.to_hex()).collect(),skills:audit.ids.clone(),discoveries:vec![]};
        let mut c=db.conn().unwrap();
        c.exec_drop("INSERT INTO knowledge_books (id,title,status) VALUES (?,?,'uploaded')",(&book,"OPT13 fixture")).unwrap();
        let a=simple_uuid();let b=simple_uuid();
        for (i,chunk) in [&a,&b].iter().enumerate(){c.exec_drop("INSERT INTO knowledge_chunks (id,book_id,chunk_index,text) VALUES (?,?,?,?)",(*chunk,&book,i as u64,"original")).unwrap();}
        let hash:String=c.query_first("SELECT SHA2('original',256)").unwrap().unwrap();drop(c);
        let ok=approval(true);
        let sources:Vec<_>=experiences.iter().map(|e|(e.experience_id,vec![book.clone()])).collect();
        db.persist_distillation_with_sources(&ok,&experiences,&skills,&[],&sources).unwrap();
        for (s,chunk) in skills.iter().zip([&a,&b]){
            db.register_skill_source_chunks(&ok,&s.skill_id,&[(book.clone(),chunk.clone(),hash.clone())]).unwrap();
        }
        for s in &skills{assert!(db.transition_skill_lifecycle(&ok,&s.skill_id,"active").unwrap());}
        db.conn().unwrap().exec_drop("UPDATE knowledge_chunks SET text='changed' WHERE id=?",(&a,)).unwrap();
        assert_eq!(db.invalidate_skills_for_changed_chunks(&ok,&book).unwrap(),2);
        assert_eq!(db.invalidate_skills_for_changed_chunks(&ok,&book).unwrap(),0);
        let states=db.load_skill_lifecycle().unwrap();
        for (i,s) in skills.iter().enumerate(){
            assert_eq!(states.iter().find(|r|r.skill_id==s.skill_id.to_hex()).unwrap().lifecycle_state,if i==1{"active"}else{"invalidated_source_changed"});
            let events:Vec<String>=db.conn().unwrap().exec("SELECT event_type FROM deputy_skill_audit_events WHERE skill_id=? ORDER BY event_id",(s.skill_id.to_hex(),)).unwrap();
            assert_eq!(events,if i==1{vec!["created","lifecycle_transition"]}else{vec!["created","lifecycle_transition","invalidated_source_changed"]});
        }
        guard.clean().unwrap();
        for id in &audit.ids{db.conn().unwrap().exec_drop("DELETE FROM deputy_skill_audit_events WHERE skill_id=?",(id,)).unwrap();}
        db.delete_book(&book).unwrap();
        for id in &audit.ids{let n:Option<u64>=db.conn().unwrap().exec_first("SELECT COUNT(*) FROM deputy_skill_source_chunks WHERE skill_id=?",(id,)).unwrap();assert_eq!(n,Some(0));}
        println!("[PASS] OPT13 audit and selective invalidation; [CLEANUP PASS]");
    }
    #[test]
    #[ignore = "Requires live MySQL and temporary database writes; run alone"]
    fn opt12_1_live_mysql_distillation_persistence(){
        let db=Mysql::new().unwrap();db.init_schema().unwrap();
        let model=format!("opt12-test-{}",simple_uuid());
        let id=|s:&str|EvidenceIdentity::derive("opt12-test",&model,s);
        let make=|n:usize,v:ExperienceVerdict|{
            let (mut e,_)=fixture(n,v);
            e.teacher_model=model.clone();e.experience_id=id(&format!("experience{}",n));e.target_claim=id(&format!("claim{}",n));
            let premise=id(&format!("premise{}",n));
            e.derivation_digest=EvidenceIdentity::derive("typed-derivation-v1",&e.target_claim.to_hex(),&premise.to_hex());
            if v==ExperienceVerdict::QuarantinedContested{e.contested_ancestors=1;}
            let mapping=(e.experience_id,vec![premise]);(e,mapping)
        };
        let (a,p)=make(1,ExperienceVerdict::Distilled);
        let (b,q)=make(3,ExperienceVerdict::QuarantinedContested);
        let (c,_)=make(2,ExperienceVerdict::Distilled);
        let first=vec![a,b];
        let (_,skills)=synthesize_governed_skills(&first,&[p,q]).unwrap();
        let (mut ea,mut eb)=(id("ea"),id("eb"));if ea.as_bytes()>eb.as_bytes(){std::mem::swap(&mut ea,&mut eb);}
        let discovery=CrossBookDiscovery{discovery_id:EvidenceIdentity::derive("cross-book-discovery-v1",&ea.to_hex(),&eb.to_hex()),book_a:format!("{}-a",model),book_b:format!("{}-b",model),evidence_a:ea,evidence_b:eb,claim_a:first[0].target_claim,claim_b:c.target_claim,similarity_billionths:1_000_000_000,discovery_score_ppm:500000};
        let guard=Cleanup{db:&db,model:model.clone(),experiences:first.iter().map(|e|e.experience_id.to_hex()).chain(std::iter::once(c.experience_id.to_hex())).collect(),skills:skills.iter().map(|s|s.skill_id.to_hex()).collect(),discoveries:vec![discovery.discovery_id.to_hex()]};
        db.persist_governed_distillation_batch(&approval(true),&first,&skills,std::slice::from_ref(&discovery)).unwrap();
        let read=||db.load_teacher_calibrations().unwrap().into_iter().find(|r|r.teacher_model==model).unwrap();
        assert_eq!((read().distilled_count,read().contested_count,read().reliability_ppm),(1,1,250000));
        db.persist_governed_distillation_batch(&approval(true),std::slice::from_ref(&c),&[],&[]).unwrap();
        assert_eq!((read().distilled_count,read().contested_count,read().reliability_ppm),(2,1,333333));
        assert!(db.persist_governed_distillation_batch(&approval(true),std::slice::from_ref(&c),&[],&[]).is_err());
        assert_eq!(read().distilled_count,2);
        assert_eq!(db.load_governed_skills(true).unwrap().into_iter().find(|s|s.skill_id==skills[0].skill_id).unwrap(),skills[0]);
        assert!(!db.load_governed_skills(false).unwrap().iter().any(|s|s.skill_id==skills[0].skill_id));
        let status:Option<String>=db.conn().unwrap().exec_first("SELECT review_status FROM deputy_cross_book_discoveries WHERE discovery_id=?",(discovery.discovery_id.to_hex(),)).unwrap();
        assert_eq!(status.as_deref(),Some("hypothesis_pending_approval"));
        let verdict:Option<String>=db.conn().unwrap().exec_first("SELECT verdict FROM deputy_distilled_experiences WHERE experience_id=?",(first[1].experience_id.to_hex(),)).unwrap();
        assert_eq!(verdict.as_deref(),Some("quarantined_contested"));
        guard.clean().unwrap();
        let mut conn=db.conn().unwrap();
        for (table,column,ids) in [("deputy_distilled_experiences","experience_id",&guard.experiences),("deputy_distilled_skills","skill_id",&guard.skills),("deputy_cross_book_discoveries","discovery_id",&guard.discoveries)]{
            for id in ids{let n:Option<u64>=conn.exec_first(format!("SELECT COUNT(*) FROM {} WHERE {}=?",table,column),(id,)).unwrap();assert_eq!(n,Some(0));}
        }
        let n:Option<u64>=conn.exec_first("SELECT COUNT(*) FROM deputy_teacher_calibrations WHERE teacher_model=?",(&model,)).unwrap();assert_eq!(n,Some(0));
        println!("[PASS] OPT-12.1 cumulative calibration, duplicate rollback, inactive skill, pending discovery; [CLEANUP PASS] four tables");
    }
}

 // OPT-12.2: stable row identity, structural deduplication and explicit lifecycle.
fn structural_signature(target:&EvidenceIdentity,premises:&[EvidenceIdentity])->EvidenceIdentity{
    let mut p=premises.to_vec();p.sort_unstable_by(|a,b|a.as_bytes().cmp(b.as_bytes()));
    let encoded=p.iter().map(|x|x.to_hex()).collect::<Vec<_>>().join("");
    EvidenceIdentity::derive("skill-structure-v1",&target.to_hex(),&encoded)
}
fn valid_source_books(b:&[String])->bool{
    b.len()<=1024&&b.iter().all(|x|deputy_field(x,36)&&x.bytes().all(|c|c.is_ascii_alphanumeric()||c==b'-'||c==b'_'))&&b.windows(2).all(|w|w[0]<w[1])
}
fn source_json(b:&[String])->String{format!("[{}]",b.iter().map(|x|crate::json::json_string(x)).collect::<Vec<_>>().join(","))}
fn parse_source_books(s:&str)->Result<Vec<String>,String>{
    if s.len()>40000{return Err("source book byte budget".into());}
    if s=="[]"{return Ok(Vec::new());}
    let body=s.strip_prefix('[').and_then(|x|x.strip_suffix(']')).ok_or("source array")?;
    let b:Vec<String>=body.split(',').map(|x|x.strip_prefix('"').and_then(|x|x.strip_suffix('"')).map(str::to_owned).ok_or("source item")).collect::<Result<_,_>>()?;
    if !valid_source_books(&b)||source_json(&b)!=s{return Err("invalid source books".into());}Ok(b)
}
fn migrate_skill_lifecycle(conn:&mut mysql::PooledConn)->Result<(),String>{
    for (column,definition) in [
        ("structural_signature","CHAR(128) CHARACTER SET ascii COLLATE ascii_bin NULL"),
        ("lifecycle_state","VARCHAR(32) NOT NULL DEFAULT 'pending_review'"),
        ("source_books_json","MEDIUMTEXT NULL"),
        ("runtime_success_count","BIGINT UNSIGNED NOT NULL DEFAULT 0"),
        ("runtime_failure_count","BIGINT UNSIGNED NOT NULL DEFAULT 0"),("chunk_provenance_complete","TINYINT(1) NOT NULL DEFAULT 0")]{
        let n:Option<u64>=conn.exec_first("SELECT COUNT(*) FROM information_schema.COLUMNS WHERE TABLE_SCHEMA=DATABASE() AND TABLE_NAME='deputy_distilled_skills' AND COLUMN_NAME=?",(column,)).map_err(|e|e.to_string())?;
        if n==Some(0){conn.query_drop(format!("ALTER TABLE deputy_distilled_skills ADD COLUMN {} {}",column,definition)).map_err(|e|e.to_string())?;}
    }
    let rows:Vec<(String,String,String)>=conn.query("SELECT skill_id,target_claim,required_premises_json FROM deputy_distilled_skills WHERE structural_signature IS NULL ORDER BY skill_id").map_err(|e|e.to_string())?;
    for (id,target,p) in rows{
        let sig=structural_signature(&EvidenceIdentity::from_hex(&target)?,&deputy_parse_ids(&p)?);
        conn.exec_drop("UPDATE deputy_distilled_skills SET structural_signature=?,source_books_json='[]',active=0,lifecycle_state='needs_review' WHERE skill_id=?",(sig.to_hex(),id)).map_err(|e|e.to_string())?;
    }
    conn.query_drop("UPDATE deputy_distilled_skills SET source_books_json='[]',active=0,lifecycle_state='needs_review' WHERE source_books_json IS NULL").map_err(|e|e.to_string())?;
    for (column,definition) in [("structural_signature","CHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL"),("source_books_json","MEDIUMTEXT NOT NULL")]{
        let nullable:Option<String>=conn.exec_first("SELECT IS_NULLABLE FROM information_schema.COLUMNS WHERE TABLE_SCHEMA=DATABASE() AND TABLE_NAME='deputy_distilled_skills' AND COLUMN_NAME=?",(column,)).map_err(|e|e.to_string())?;
        if nullable.as_deref()==Some("YES"){conn.query_drop(format!("ALTER TABLE deputy_distilled_skills MODIFY COLUMN {} {}",column,definition)).map_err(|e|e.to_string())?;}
    }
    let n:Option<u64>=conn.query_first("SELECT COUNT(*) FROM information_schema.STATISTICS WHERE TABLE_SCHEMA=DATABASE() AND TABLE_NAME='deputy_distilled_skills' AND INDEX_NAME='uq_deputy_skill_structure' AND NON_UNIQUE=0").map_err(|e|e.to_string())?;
    if n==Some(0){conn.query_drop("ALTER TABLE deputy_distilled_skills ADD UNIQUE INDEX uq_deputy_skill_structure (structural_signature)").map_err(|e|format!("structural migration requires duplicate review: {}",e))?;}
    conn.query_drop("CREATE TABLE IF NOT EXISTS deputy_skill_source_books (  book_id VARCHAR(255) CHARACTER SET utf8mb4 COLLATE utf8mb4_bin NOT NULL,  skill_id CHAR(128) CHARACTER SET ascii COLLATE ascii_bin NOT NULL,  PRIMARY KEY (book_id,skill_id), INDEX idx_deputy_skill_book_skill (skill_id),  CONSTRAINT fk_deputy_skill_book_skill FOREIGN KEY (skill_id) REFERENCES deputy_distilled_skills(skill_id) ON DELETE CASCADE ) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4").map_err(|e|e.to_string())?;
    let mut tx=conn.start_transaction(mysql::TxOpts::default()).map_err(|e|e.to_string())?;
    let rows:Vec<(String,String)>=tx.query("SELECT skill_id,source_books_json FROM deputy_distilled_skills ORDER BY skill_id FOR UPDATE").map_err(|e|e.to_string())?;
    for (id,books) in rows{for book in parse_source_books(&books)?{
        tx.exec_drop("INSERT INTO deputy_skill_source_books (book_id,skill_id) VALUES (?,?) ON DUPLICATE KEY UPDATE skill_id=skill_id",(&book,&id)).map_err(|e|e.to_string())?;
    }}
    tx.commit().map_err(|e|e.to_string())
}
fn merge_persisted_skill(tx:&mut mysql::Transaction<'_>,s:&DistilledSkill,books:&[String],complete:bool)->Result<(),String>{
    let sig=structural_signature(&s.target_claim,&s.required_premises).to_hex();
    let previous:Option<(String,u32)>=tx.exec_first("SELECT lifecycle_state,skill_confidence_ppm FROM deputy_distilled_skills WHERE structural_signature=? FOR UPDATE",(&sig,)).map_err(|e|e.to_string())?;
    tx.exec_drop("INSERT INTO deputy_distilled_skills (skill_id,target_claim,required_premises_json,supporting_experiences_json,skill_confidence_ppm,min_supporting_books,depth,active,structural_signature,source_books_json,lifecycle_state) VALUES (?,?,?,?,?,?,?,0,?,?,?) ON DUPLICATE KEY UPDATE skill_id=skill_id",
        (s.skill_id.to_hex(),s.target_claim.to_hex(),deputy_id_json(&s.required_premises),deputy_id_json(&s.supporting_experiences),s.skill_confidence_ppm,s.min_supporting_books as u64,s.depth as u64,&sig,source_json(books),if complete{"pending_review"}else{"needs_review"})).map_err(|e|e.to_string())?;
    let row:(String,String,String,String,String,String)=tx.exec_first("SELECT skill_id,target_claim,required_premises_json,supporting_experiences_json,source_books_json,lifecycle_state FROM deputy_distilled_skills WHERE structural_signature=? FOR UPDATE",(&sig,)).map_err(|e|e.to_string())?.ok_or("structural identity conflict")?;
    if row.1!=s.target_claim.to_hex()||row.2!=deputy_id_json(&s.required_premises){return Err("structural collision".into());}
    let mut ids=deputy_parse_ids(&row.3)?;ids.extend_from_slice(&s.supporting_experiences);ids.sort_unstable_by(|a,b|a.as_bytes().cmp(b.as_bytes()));ids.dedup();
    let mut merged=parse_source_books(&row.4)?;merged.extend_from_slice(books);merged.sort();merged.dedup();
    if !deputy_ids(&ids)||!valid_source_books(&merged){return Err("merged skill budget".into());}
    // Unknown historical provenance cannot be repaired by adding unrelated new evidence.
    let state=if row.5=="invalidated_source_changed"{"invalidated_source_changed"}else if !complete||row.4=="[]"||row.5=="needs_review"{"needs_review"}else{"pending_review"};
    tx.exec_drop("UPDATE deputy_distilled_skills SET supporting_experiences_json=?,source_books_json=?,skill_confidence_ppm=LEAST(skill_confidence_ppm,?),min_supporting_books=LEAST(min_supporting_books,?),depth=GREATEST(depth,?),active=0,lifecycle_state=? WHERE skill_id=?",
        (deputy_id_json(&ids),source_json(&merged),s.skill_confidence_ppm,s.min_supporting_books as u64,s.depth as u64,state,&row.0)).map_err(|e|e.to_string())?;
    tx.exec_drop("UPDATE deputy_distilled_skills SET chunk_provenance_complete=0 WHERE skill_id=?",(&row.0,)).map_err(|e|e.to_string())?;
    tx.exec_drop("DELETE FROM deputy_skill_source_chunks WHERE skill_id=?",(&row.0,)).map_err(|e|e.to_string())?;
    append_skill_audit(tx,&row.0,if previous.is_some(){"merged"}else{"created"},previous.as_ref().map(|(s,c)|(s.as_str(),*c)),"governed distillation")?;
    for book in merged {tx.exec_drop("INSERT INTO deputy_skill_source_books (book_id,skill_id) VALUES (?,?) ON DUPLICATE KEY UPDATE skill_id=skill_id",(&book,&row.0)).map_err(|e|e.to_string())?;}
    Ok(())
}
fn lifecycle_transition(from:&str,to:&str)->bool{
    match from{
        "pending_review"=>matches!(to,"pending_review"|"active"|"needs_review"|"invalidated_source_changed"),
        "active"=>matches!(to,"active"|"needs_review"|"invalidated_source_changed"),
        "needs_review"=>matches!(to,"needs_review"|"pending_review"|"invalidated_source_changed"),
        "invalidated_source_changed"=>to=="invalidated_source_changed",
        _=>false
    }
}
pub(crate) struct PersistedSkillState{
    pub skill_id:String,pub lifecycle_state:String,pub source_books:Vec<String>,pub runtime_success_count:u64,pub runtime_failure_count:u64,
}
impl Mysql{
    pub(crate) fn transition_skill_lifecycle(&self,approval:&CycleApproval,skill_id:&EvidenceIdentity,next_state:&str)->Result<bool,String>{
        if !approval.is_approved(){return Err("lifecycle not approved".into());}
        if !matches!(next_state,"pending_review"|"active"|"needs_review"|"invalidated_source_changed"){return Err("invalid lifecycle state".into());}
        let mut conn=self.conn()?;let mut tx=conn.start_transaction(mysql::TxOpts::default()).map_err(|e|e.to_string())?;
        let row:Option<(String,String,u32)>=tx.exec_first("SELECT lifecycle_state,source_books_json,skill_confidence_ppm FROM deputy_distilled_skills WHERE skill_id=? FOR UPDATE",(skill_id.to_hex(),)).map_err(|e|e.to_string())?;
        let Some((old,books,confidence))=row else{return Ok(false);};
        if !lifecycle_transition(&old,next_state)||((next_state=="active"||next_state=="pending_review")&&parse_source_books(&books)?.is_empty()){return Err("lifecycle transition denied".into());}
        tx.exec_drop("UPDATE deputy_distilled_skills SET lifecycle_state=?,active=? WHERE skill_id=?",(next_state,next_state=="active",skill_id.to_hex())).map_err(|e|e.to_string())?;
        append_skill_audit(&mut tx,&skill_id.to_hex(),"lifecycle_transition",Some((&old,confidence)),"operator approved transition")?;
        tx.commit().map_err(|e|e.to_string())?;Ok(true)
    }
    pub(crate) fn record_skill_runtime_outcome(&self,approval:&CycleApproval,skill_id:&EvidenceIdentity,succeeded:bool)->Result<bool,String>{
        if !approval.is_approved(){return Err("runtime outcome not approved".into());}
        let mut conn=self.conn()?;let mut tx=conn.start_transaction(mysql::TxOpts::default()).map_err(|e|e.to_string())?;
        let row:Option<(String,u64,u64,u32)>=tx.exec_first("SELECT lifecycle_state,runtime_success_count,runtime_failure_count,skill_confidence_ppm FROM deputy_distilled_skills WHERE skill_id=? FOR UPDATE",(skill_id.to_hex(),)).map_err(|e|e.to_string())?;
        let Some((state,s,f,confidence))=row else{return Ok(false);};
        if state!="active"{return Err("runtime feedback requires active skill".into());}
        let s=s.checked_add(if succeeded{1}else{0}).ok_or("runtime count overflow")?;
        let f=f.checked_add(if succeeded{0}else{1}).ok_or("runtime count overflow")?;
        let review=f>=3&&f>s;
        tx.exec_drop("UPDATE deputy_distilled_skills SET runtime_success_count=?,runtime_failure_count=?,lifecycle_state=?,active=? WHERE skill_id=?",(s,f,if review{"needs_review"}else{"active"},!review,skill_id.to_hex())).map_err(|e|e.to_string())?;
        append_skill_audit(&mut tx,&skill_id.to_hex(),"runtime_feedback",Some((&state,confidence)),if succeeded{"operator reported success"}else{"operator reported failure"})?;
        tx.commit().map_err(|e|e.to_string())?;Ok(true)
    }
    pub(crate) fn invalidate_skills_for_book(&self,approval:&CycleApproval,book_id:&str)->Result<usize,String>{
        if !approval.is_approved()||!valid_source_books(&[book_id.to_owned()]){return Err("source invalidation denied".into());}
        let mut conn=self.conn()?;let mut tx=conn.start_transaction(mysql::TxOpts::default()).map_err(|e|e.to_string())?;
        let n=invalidate_book_skills_tx(&mut tx,book_id)?;
        tx.commit().map_err(|e|e.to_string())?;Ok(n)
    }
    pub(crate) fn load_skill_lifecycle(&self)->Result<Vec<PersistedSkillState>,String>{
        let rows:Vec<(String,String,String,u64,u64)>=self.conn()?.exec("SELECT skill_id,lifecycle_state,source_books_json,runtime_success_count,runtime_failure_count FROM deputy_distilled_skills ORDER BY skill_id LIMIT ?",((DEPUTY_LOAD_MAX+1) as u64,)).map_err(|e|e.to_string())?;
        if rows.len()>DEPUTY_LOAD_MAX{return Err("lifecycle load budget".into());}
        rows.into_iter().map(|(id,state,books,s,f)|{
            EvidenceIdentity::from_hex(&id)?;
            if !lifecycle_transition(&state,&state){return Err("invalid stored lifecycle".into());}
            Ok(PersistedSkillState{skill_id:id,lifecycle_state:state,source_books:parse_source_books(&books)?,runtime_success_count:s,runtime_failure_count:f})
        }).collect()
    }
}

fn invalidate_book_skills_tx(tx:&mut mysql::Transaction<'_>,book:&str)->Result<usize,String>{
    let ids:Vec<String>=tx.exec("SELECT skill_id FROM deputy_skill_source_books WHERE book_id=? ORDER BY skill_id FOR UPDATE",(book,)).map_err(|e|e.to_string())?;
    invalidate_skill_ids(tx,ids,"book source changed")
}

fn append_skill_audit(tx:&mut mysql::Transaction<'_>,id:&str,kind:&str,previous:Option<(&str,u32)>,reason:&str)->Result<(),String>{
    let (state,confidence):(String,u32)=tx.exec_first("SELECT lifecycle_state,skill_confidence_ppm FROM deputy_distilled_skills WHERE skill_id=? FOR UPDATE",(id,)).map_err(|e|e.to_string())?.ok_or("missing audit skill")?;
    tx.exec_drop("INSERT INTO deputy_skill_audit_events (skill_id,event_type,prev_state,next_state,prev_confidence_ppm,next_confidence_ppm,reason) VALUES (?,?,?,?,?,?,?)",(id,kind,previous.map(|p|p.0),state,previous.map(|p|p.1),confidence,reason)).map_err(|e|e.to_string())
}
fn invalidate_skill_ids(tx:&mut mysql::Transaction<'_>,ids:Vec<String>,reason:&str)->Result<usize,String>{
    let mut n=0usize;
    for id in ids{
        let row:Option<(String,u32)>=tx.exec_first("SELECT lifecycle_state,skill_confidence_ppm FROM deputy_distilled_skills WHERE skill_id=? FOR UPDATE",(&id,)).map_err(|e|e.to_string())?;
        if let Some((state,confidence))=row{
            if state=="invalidated_source_changed"{continue;}
            tx.exec_drop("UPDATE deputy_distilled_skills SET lifecycle_state='invalidated_source_changed',active=0 WHERE skill_id=?",(&id,)).map_err(|e|e.to_string())?;
            append_skill_audit(tx,&id,"invalidated_source_changed",Some((&state,confidence)),reason)?;
            n+=1;
        }
    }
    Ok(n)
}
fn valid_chunk_hash(hash:&str)->bool{hash.len()==64&&hash.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))}
#[test]
fn opt13_1_chunk_hash_contract(){
    assert!(valid_chunk_hash(&"a".repeat(64)));
    assert!(!valid_chunk_hash(&"A".repeat(64)));
    assert!(!valid_chunk_hash(&"a".repeat(63)));
    assert!(!valid_chunk_hash(&"g".repeat(64)));
}
pub(crate) type SkillAuditEvent=(u64,String,String,Option<String>,String,Option<u32>,u32,String,String);
impl Mysql{
    pub(crate) fn load_recent_skill_audit(&self)->Result<Vec<SkillAuditEvent>,String>{
        self.conn()?.query("SELECT event_id,skill_id,event_type,prev_state,next_state,prev_confidence_ppm,next_confidence_ppm,reason,CAST(created_at AS CHAR) FROM deputy_skill_audit_events ORDER BY event_id DESC LIMIT 64").map_err(|e|e.to_string())
    }
    // Caller attests complete dependency coverage across ALL supporting books.
    pub(crate) fn register_skill_source_chunks(&self,approval:&CycleApproval,skill:&EvidenceIdentity,chunks:&[(String,String,String)])->Result<(),String>{
        if !approval.is_approved()||chunks.is_empty()||chunks.len()>1024{return Err("chunk provenance denied".into());}
        let mut seen=HashSet::new();let mut books=Vec::new();
        for (book,id,hash) in chunks{
            if !valid_source_books(&[book.clone()])||!deputy_field(id,36)||!id.is_ascii()||!valid_chunk_hash(hash)||!seen.insert((book,id)){return Err("invalid chunk provenance".into());}
            books.push(book.clone());
        }
        books.sort();books.dedup();
        let mut conn=self.conn()?;let mut tx=conn.start_transaction(mysql::TxOpts::default()).map_err(|e|e.to_string())?;
        for book in &books{
            let canonical:Option<String>=tx.exec_first("SELECT id FROM knowledge_books WHERE id=? AND is_active=1 FOR UPDATE",(book,)).map_err(|e|e.to_string())?;
            if canonical.as_ref()!=Some(book){return Err("source book unavailable".into());}
        }
        let id=skill.to_hex();
        let row:Option<(String,String)>=tx.exec_first("SELECT lifecycle_state,source_books_json FROM deputy_distilled_skills WHERE skill_id=? FOR UPDATE",(&id,)).map_err(|e|e.to_string())?;
        let (state,stored)=row.ok_or("missing skill")?;
        if state!="pending_review"||parse_source_books(&stored)?!=books{return Err("incomplete source coverage".into());}
        for (book,chunk,hash) in chunks{
            let actual:Option<(String,String)>=tx.exec_first("SELECT id,SHA2(text,256) FROM knowledge_chunks WHERE book_id=? AND id=? FOR UPDATE",(book,chunk)).map_err(|e|e.to_string())?;
            if actual.as_ref()!=Some(&(chunk.clone(),hash.clone())){return Err("chunk digest mismatch".into());}
        }
        tx.exec_drop("DELETE FROM deputy_skill_source_chunks WHERE skill_id=?",(&id,)).map_err(|e|e.to_string())?;
        for (book,chunk,hash) in chunks{tx.exec_drop("INSERT INTO deputy_skill_source_chunks (book_id,chunk_id,chunk_sha256,skill_id) VALUES (?,?,?,?)",(book,chunk,hash,&id)).map_err(|e|e.to_string())?;}
        tx.exec_drop("UPDATE deputy_distilled_skills SET chunk_provenance_complete=1 WHERE skill_id=?",(&id,)).map_err(|e|e.to_string())?;
        tx.commit().map_err(|e|e.to_string())
    }
    pub(crate) fn invalidate_skills_for_changed_chunks(&self,approval:&CycleApproval,book_id:&str)->Result<usize,String>{
        if !approval.is_approved()||!valid_source_books(&[book_id.to_owned()]){return Err("chunk invalidation denied".into());}
        let mut conn=self.conn()?;let mut tx=conn.start_transaction(mysql::TxOpts::default()).map_err(|e|e.to_string())?;
        let canonical:Option<String>=tx.exec_first("SELECT id FROM knowledge_books WHERE id=? FOR UPDATE",(book_id,)).map_err(|e|e.to_string())?;
        if canonical.as_deref()!=Some(book_id){return Err("source book unavailable".into());}
        let ids:Vec<String>=tx.exec("SELECT b.skill_id FROM deputy_skill_source_books b JOIN deputy_distilled_skills s ON s.skill_id=b.skill_id WHERE b.book_id=? AND (s.chunk_provenance_complete=0 OR NOT EXISTS (SELECT 1 FROM deputy_skill_source_chunks c WHERE c.book_id=b.book_id AND c.skill_id=b.skill_id) OR EXISTS (SELECT 1 FROM deputy_skill_source_chunks c LEFT JOIN knowledge_chunks k ON BINARY k.id=c.chunk_id AND BINARY k.book_id=c.book_id WHERE c.book_id=b.book_id AND c.skill_id=b.skill_id AND (k.id IS NULL OR SHA2(k.text,256)<>c.chunk_sha256))) ORDER BY b.skill_id FOR UPDATE",(book_id,)).map_err(|e|e.to_string())?;
        let n=invalidate_skill_ids(&mut tx,ids,"chunk changed, missing or incomplete provenance")?;
        tx.commit().map_err(|e|e.to_string())?;Ok(n)
    }
}

pub struct MysqlLexicalHybridRetriever<'a>{pub db:&'a Mysql}
impl crate::retrieval::SemanticCandidateRetriever for MysqlLexicalHybridRetriever<'_>{
    fn retrieve_candidates(&self,q:&crate::retrieval::RetrievalQuery)->Result<Vec<crate::retrieval::RetrievalCandidate>,String>{
        use crate::retrieval::{CandidateReranker,DeterministicRrfReranker,RetrievalCandidate,MAX_TOP_K};
        q.validate()?;
        if q.allowed_book_ids.is_empty(){return Ok(vec![]);}
        let placeholders=vec!["?";q.allowed_book_ids.len()].join(",");
        let allowed:Vec<mysql::Value>=q.allowed_book_ids.iter().map(|s|mysql::Value::from(s.as_str())).collect();
        let mut conn=self.db.conn()?;
        let mut tx=conn.start_transaction(mysql::TxOpts::default().set_isolation_level(Some(mysql::IsolationLevel::RepeatableRead))).map_err(|e|e.to_string())?;
        let mut candidates=Vec::new();
        if !q.text.trim().is_empty(){
            let sql=format!("SELECT k.id,b.id FROM knowledge_chunks k JOIN knowledge_books b ON b.id=k.book_id WHERE b.is_active=TRUE AND b.status='indexed' AND BINARY b.id IN ({}) AND MATCH(k.text) AGAINST (? IN NATURAL LANGUAGE MODE)>0 ORDER BY MATCH(k.text) AGAINST (? IN NATURAL LANGUAGE MODE) DESC,BINARY b.id,BINARY k.id LIMIT 50",placeholders);
            let mut params=allowed.clone();params.push(mysql::Value::from(q.text.as_str()));params.push(mysql::Value::from(q.text.as_str()));
            let rows:Vec<(String,String)>=tx.exec(sql,mysql::Params::Positional(params)).map_err(|e|e.to_string())?;
            for (i,(chunk_id,book_id)) in rows.into_iter().enumerate(){
                candidates.push(RetrievalCandidate{chunk_id,book_id,score_ppm:0,lexical_rank:Some(i as u32+1),vector_rank:None,backend:"mysql_fulltext"});
            }
        }
        // Exact technical-token branch: FULLTEXT cannot see symbol tokens
        // such as "c++" (MySQL drops '+' and sub-3-char words), so a query
        // naming such a symbol ("چیست C++؟") would never produce lexical
        // candidates. Literal substring search makes those chunks
        // candidates; the caller's lexical gate still decides relevance.
        // Ranks continue after FULLTEXT ranks and stay within the RRF cap.
        let tech_tokens:Vec<String>=crate::embedding::tokenize(&q.text).into_iter()
            .filter(|t|t.contains('+')||t.contains('#')).collect();
        if !tech_tokens.is_empty(){
            let mut next_rank=candidates.iter().filter(|c|c.lexical_rank.is_some()).count() as u32+1;
            for token in &tech_tokens{
                if next_rank>50{break;}
                let escaped=token.replace('!',"!!").replace('%',"!%").replace('_',"!_");
                let pattern=format!("%{escaped}%");
                let sql=format!("SELECT k.id,b.id FROM knowledge_chunks k JOIN knowledge_books b ON b.id=k.book_id WHERE b.is_active=TRUE AND b.status='indexed' AND BINARY b.id IN ({}) AND k.text LIKE ? ESCAPE '!' ORDER BY BINARY b.id,BINARY k.id LIMIT 50",placeholders);
                let mut params=allowed.clone();params.push(mysql::Value::from(pattern.as_str()));
                let rows:Vec<(String,String)>=tx.exec(sql,mysql::Params::Positional(params)).map_err(|e|e.to_string())?;
                for (chunk_id,book_id) in rows{
                    if next_rank>50{break;}
                    candidates.push(RetrievalCandidate{chunk_id,book_id,score_ppm:0,lexical_rank:Some(next_rank),vector_rank:None,backend:"mysql_exact_token"});
                    next_rank+=1;
                }
            }
        }
        if !q.vector_ranked_chunk_ids.is_empty(){
            let sql=format!("SELECT k.id,b.id FROM knowledge_chunks k JOIN knowledge_books b ON b.id=k.book_id WHERE b.is_active=TRUE AND b.status='indexed' AND BINARY b.id IN ({}) AND BINARY k.id IN ({}) LIMIT {}",placeholders,vec!["?";q.vector_ranked_chunk_ids.len()].join(","),MAX_TOP_K);
            let mut params=allowed;params.extend(q.vector_ranked_chunk_ids.iter().map(|s|mysql::Value::from(s.as_str())));
            let rows:Vec<(String,String)>=tx.exec(sql,mysql::Params::Positional(params)).map_err(|e|e.to_string())?;
            for (chunk_id,book_id) in rows{
                let rank=q.vector_ranked_chunk_ids.iter().position(|s|s==&chunk_id).ok_or("unexpected vector candidate")? as u32+1;
                candidates.push(RetrievalCandidate{chunk_id,book_id,score_ppm:0,lexical_rank:None,vector_rank:Some(rank),backend:"upstream_vector"});
            }
        }
        tx.commit().map_err(|e|e.to_string())?;
        DeterministicRrfReranker.rerank(q,candidates)
    }
}
#[test]
#[ignore = "Requires live MySQL and temporary database writes; run alone"]
fn opt14_1_live_mysql_hybrid_fulltext_retrieval(){
    use crate::retrieval::{RetrievalQuery,SemanticCandidateRetriever};
    let db=Mysql::new().unwrap();db.init_schema().unwrap();db.init_schema().unwrap();
    let book=simple_uuid();let excluded=simple_uuid();
    struct Guard<'a>{db:&'a Mysql,ids:Vec<String>}
    impl Drop for Guard<'_>{fn drop(&mut self){for id in &self.ids{if let Err(e)=self.db.delete_book(id){eprintln!("retrieval cleanup: {}",e);}}}}
    let guard=Guard{db:&db,ids:vec![book.clone(),excluded.clone()]};
    let a=simple_uuid();let b=simple_uuid();let c=simple_uuid();
    let term=format!("madarretrieval{}",book.replace("-",""));
    let mut conn=db.conn().unwrap();
    for id in &guard.ids{conn.exec_drop("INSERT INTO knowledge_books (id,title,status,is_active) VALUES (?,?,'indexed',1)",(id,"OPT14 fixture")).unwrap();}
    for (id,owner,body) in [(&a,&book,term.as_str()),(&b,&book,"unrelated astronomy"),(&c,&excluded,term.as_str())]{
        conn.exec_drop("INSERT INTO knowledge_chunks (id,book_id,chunk_index,text) VALUES (?,?,0,?)",(id,owner,body)).unwrap();
    }
    drop(conn);
    let mut q=RetrievalQuery{text:term,vector:Some(vec![1.0]),allowed_book_ids:[book.clone()].into_iter().collect(),top_k:50,vector_ranked_chunk_ids:vec![a.clone(),b.clone(),c.clone()]};
    let engine=MysqlLexicalHybridRetriever{db:&db};
    let rows=engine.retrieve_candidates(&q).unwrap();
    assert_eq!(rows.len(),2);assert_eq!(rows[0].chunk_id,a);assert_eq!(rows[0].score_ppm,1_000_000);
    assert_eq!(rows[1].chunk_id,b);assert_eq!(rows[1].lexical_rank,None);
    q.top_k=1;assert_eq!(engine.retrieve_candidates(&q).unwrap().len(),1);
    db.set_book_active(&book,false).unwrap();assert!(engine.retrieve_candidates(&q).unwrap().is_empty());
    for id in &guard.ids{db.delete_book(id).unwrap();assert!(db.get_book(id).unwrap().is_none());}
    for id in [&a,&b,&c]{let n:Option<u64>=db.conn().unwrap().exec_first("SELECT COUNT(*) FROM knowledge_chunks WHERE id=?",(id,)).unwrap();assert_eq!(n,Some(0));}
    println!("[PASS] OPT14 hybrid FULLTEXT retrieval; [CLEANUP PASS]");
}

#[test]
#[ignore = "Requires live MySQL and temporary database writes; run alone"]
fn opt14_2_live_faiss_mysql_hybrid_search(){
    use crate::retrieval::{RetrievalQuery,SemanticCandidateRetriever};
    let db=Mysql::new().unwrap();db.init_schema().unwrap();db.init_schema().unwrap();
    let book=simple_uuid();let excluded=simple_uuid();
    struct Guard<'a>{db:&'a Mysql,ids:Vec<String>}
    impl Drop for Guard<'_>{fn drop(&mut self){for id in &self.ids{if let Err(e)=self.db.delete_book(id){eprintln!("retrieval cleanup: {}",e);}}}}
    let guard=Guard{db:&db,ids:vec![book.clone(),excluded.clone()]};
    let a=simple_uuid();let b=simple_uuid();let c=simple_uuid();
    let term=format!("madarretrieval{}",book.replace("-",""));
    let mut conn=db.conn().unwrap();
    for id in &guard.ids{conn.exec_drop("INSERT INTO knowledge_books (id,title,status,is_active) VALUES (?,?,'indexed',1)",(id,"OPT14 fixture")).unwrap();}
    for (id,owner,body) in [(&a,&book,term.as_str()),(&b,&book,"unrelated astronomy"),(&c,&excluded,term.as_str())]{
        conn.exec_drop("INSERT INTO knowledge_chunks (id,book_id,chunk_index,text) VALUES (?,?,0,?)",(id,owner,body)).unwrap();
    }
    drop(conn);
    let mut q=RetrievalQuery{text:term,vector:Some(vec![1.0]),allowed_book_ids:[book.clone()].into_iter().collect(),top_k:50,vector_ranked_chunk_ids:vec![a.clone(),b.clone(),c.clone()]};
    let mut first=crate::faiss::FaissStore::new(2).unwrap();
    first.add(&[1.0,0.0,0.0,1.0],&[a.clone(),b.clone()]).unwrap();
    let mut second=crate::faiss::FaissStore::new(2).unwrap();
    second.add(&[1.0,0.0],&[c.clone()]).unwrap();
    q.vector=Some(vec![1.0,0.0]);q.vector_ranked_chunk_ids.clear();
    let engine=crate::retrieval::FaissMysqlHybridRetriever{db:&db,indexes:vec![(book.clone(),first),(excluded.clone(),second)]};
    let rows=engine.retrieve_candidates(&q).unwrap();
    assert_eq!(rows.len(),2);assert_eq!(rows[0].chunk_id,a);assert_eq!(rows[0].score_ppm,1_000_000);
    assert_eq!(rows[1].chunk_id,b);assert_eq!(rows[1].lexical_rank,None);
    q.top_k=1;assert_eq!(engine.retrieve_candidates(&q).unwrap().len(),1);
    db.set_book_active(&book,false).unwrap();assert!(engine.retrieve_candidates(&q).unwrap().is_empty());
    for id in &guard.ids{db.delete_book(id).unwrap();assert!(db.get_book(id).unwrap().is_none());}
    for id in [&a,&b,&c]{let n:Option<u64>=db.conn().unwrap().exec_first("SELECT COUNT(*) FROM knowledge_chunks WHERE id=?",(id,)).unwrap();assert_eq!(n,Some(0));}
    println!("[PASS] OPT14.2 FAISS hybrid FULLTEXT retrieval; [CLEANUP PASS]");
}

impl Mysql{
    pub(crate) fn active_vector_count(&self)->Result<usize,String>{
        let n:Option<u64>=self.conn()?.query_first("SELECT COUNT(*) FROM knowledge_vectors v JOIN knowledge_chunks c ON c.id=v.chunk_id JOIN knowledge_books b ON b.id=c.book_id WHERE b.is_active=TRUE").map_err(|e|e.to_string())?;
        usize::try_from(n.ok_or("missing vector count")?).map_err(|e|e.to_string())
    }
}

#[test]
#[ignore = "Requires live MySQL and temporary database writes; run alone"]
fn opt14_3_live_resident_global_hybrid_search(){
    use crate::retrieval::{RetrievalQuery,SemanticCandidateRetriever,GlobalFaissMysqlHybridRetriever};
    use std::sync::Arc;
    let db=Arc::new(Mysql::new().unwrap());db.init_schema().unwrap();
    // Global index must have a homogeneous dimension. Use the existing dimension if present.
    let dim=db.get_vectors(None).unwrap().first().map(|v|v.2 as usize).unwrap_or(2);
    assert!(dim>=2&&dim<=4096);
    let book=simple_uuid();let chunk=simple_uuid();
    let root=std::env::temp_dir().join(format!("madar-opt14-3-{}",simple_uuid()));
    struct Guard<'a>{db:&'a Mysql,book:String,root:std::path::PathBuf}
    impl Drop for Guard<'_>{fn drop(&mut self){let _=self.db.delete_book(&self.book);let _=std::fs::remove_dir_all(&self.root);}}
    let guard=Guard{db:&db,book:book.clone(),root:root.clone()};
    db.conn().unwrap().exec_drop("INSERT INTO knowledge_books (id,title,status,is_active) VALUES (?,?,'indexed',1)",(&book,"OPT14.3 fixture")).unwrap();
    let mut vector=vec![0.0f32;dim];vector[0]=1.0;
    let term=format!("madarresident{}",book.replace("-",""));
    db.insert_chunk_with_vector(&ChunkInsert{id:chunk.clone(),book_id:book.clone(),chapter_id:None,section_id:None,chunk_index:0,page_number:None,chapter:None,heading:None,text:term.clone(),token_count:1,vector:vector.iter().flat_map(|v|v.to_le_bytes()).collect(),dim:dim as i32,model_id:None,model_version:None}).unwrap();
    let pipe=crate::pipeline::Pipeline::new(db.clone(),root.clone()).unwrap();
    let q=RetrievalQuery{text:term,vector:Some(vector),allowed_book_ids:[book.clone()].into_iter().collect(),top_k:50,vector_ranked_chunk_ids:vec![]};
    let first;
    {
        let _fence=retrieval_read_fence().unwrap();
        first=pipe.ensure_global_index().unwrap();
        let second=pipe.ensure_global_index().unwrap();assert!(Arc::ptr_eq(&first,&second));
        let engine=GlobalFaissMysqlHybridRetriever{db:&db,index:&first};
        assert!(engine.retrieve_candidates(&q).unwrap().iter().any(|c|c.chunk_id==chunk));
    }
    db.set_book_active(&book,false).unwrap();
    {
        let _fence=retrieval_read_fence().unwrap();
        let second=pipe.ensure_global_index().unwrap();assert!(!Arc::ptr_eq(&first,&second));
        assert!(GlobalFaissMysqlHybridRetriever{db:&db,index:&second}.retrieve_candidates(&q).unwrap().is_empty());
    }
    pipe.rebuild_global_index().unwrap();
    db.delete_book(&book).unwrap();assert!(db.get_book(&book).unwrap().is_none());
    let n:Option<u64>=db.conn().unwrap().exec_first("SELECT COUNT(*) FROM knowledge_vectors WHERE chunk_id=?",(&chunk,)).unwrap();assert_eq!(n,Some(0));
    drop(pipe);drop(guard);assert!(!root.exists());
    println!("[PASS] OPT14.3 resident global cache; [CLEANUP PASS]");
}

const CHUNK_BATCH_MAX:usize=200;
fn validated_chunk_batch(ids:&[String])->Result<Vec<String>,String>{
    if ids.len()>CHUNK_BATCH_MAX{return Err("chunk batch exceeds 200".into());}
    let mut unique=std::collections::BTreeSet::new();
    for id in ids{
        if id.is_empty()||id.len()>36||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_'){
            return Err("invalid chunk identifier".into());
        }
        unique.insert(id.clone());
    }
    Ok(unique.into_iter().collect())
}
impl Mysql{
    pub(crate) fn chunk_books_by_ids(&self,ids:&[String])->Result<std::collections::HashMap<String,String>,String>{
        let ids=validated_chunk_batch(ids)?;
        if ids.is_empty(){return Ok(std::collections::HashMap::new());}
        let sql=format!("SELECT id, book_id FROM knowledge_chunks WHERE id IN ({})",vec!["?";ids.len()].join(","));
        let params=mysql::Params::Positional(ids.iter().map(|s|mysql::Value::from(s.as_str())).collect());
        let rows:Vec<(String,String)>=self.conn()?.exec(sql,params).map_err(|e|format!("chunk_books_by_ids: {}",e))?;
        Ok(rows.into_iter().filter(|(id,_)|ids.binary_search(id).is_ok()).collect())
    }
    pub(crate) fn get_chunks_by_ids(&self,ids:&[String])->Result<std::collections::HashMap<String,crate::pipeline::ChunkMeta>,String>{
        let ids=validated_chunk_batch(ids)?;
        if ids.is_empty(){return Ok(std::collections::HashMap::new());}
        let sql=format!("SELECT id, book_id, text, chapter, heading, page_number FROM knowledge_chunks WHERE id IN ({})",vec!["?";ids.len()].join(","));
        let params=mysql::Params::Positional(ids.iter().map(|s|mysql::Value::from(s.as_str())).collect());
        let rows:Vec<(String,String,String,Option<String>,Option<String>,Option<i32>)>=self.conn()?.exec(sql,params).map_err(|e|format!("get_chunks_by_ids: {}",e))?;
        Ok(rows.into_iter().filter(|(id,_,_,_,_,_)|ids.binary_search(id).is_ok()).map(|(id,book_id,text,chapter,heading,page_number)|(id.clone(),crate::pipeline::ChunkMeta{id,book_id,text,chapter,heading,page_number:page_number.unwrap_or(0)})).collect())
    }
}
#[test]
fn opt14_4_batch_lookup_bounds_and_dedup(){
    assert!(validated_chunk_batch(&[]).unwrap().is_empty());
    assert_eq!(validated_chunk_batch(&["b".into(),"a".into(),"b".into()]).unwrap(),vec!["a","b"]);
    assert_eq!(validated_chunk_batch(&(0..200).map(|i|format!("id-{}",i)).collect::<Vec<_>>()).unwrap().len(),200);
    assert!(validated_chunk_batch(&vec!["a".into();201]).is_err());
    for id in ["","a b","a'","é","a\n","a/b"]{assert!(validated_chunk_batch(&[id.into()]).is_err());}
    assert!(validated_chunk_batch(&["a".repeat(37)]).is_err());
}
#[test]
#[ignore = "Requires live MySQL and temporary database writes; run alone"]
fn opt14_4_live_batch_hybrid_search(){
    use crate::retrieval::{RetrievalQuery,SemanticCandidateRetriever,GlobalFaissMysqlHybridRetriever};
    let db=Mysql::new().unwrap();db.init_schema().unwrap();
    let book=simple_uuid();let excluded=simple_uuid();
    struct Guard<'a>{db:&'a Mysql,ids:Vec<String>}
    impl Drop for Guard<'_>{fn drop(&mut self){for id in &self.ids{let _=self.db.delete_book(id);}}}
    let guard=Guard{db:&db,ids:vec![book.clone(),excluded.clone()]};
    let term=format!("madarbatch{}",book.replace("-",""));
    let a=simple_uuid();let b=simple_uuid();let c=simple_uuid();let missing=simple_uuid();
    let mut conn=db.conn().unwrap();
    for id in &guard.ids{conn.exec_drop("INSERT INTO knowledge_books (id,title,status,is_active) VALUES (?,?,'indexed',1)",(id,"OPT14.4 fixture")).unwrap();}
    for (i,(id,owner,body)) in [(&a,&book,term.as_str()),(&b,&book,"unrelated astronomy"),(&c,&excluded,term.as_str())].into_iter().enumerate(){
        conn.exec_drop("INSERT INTO knowledge_chunks (id,book_id,chunk_index,text,page_number) VALUES (?,?,?,?,?)",(id,owner,i as i32,body,7)).unwrap();
    }
    drop(conn);
    let ids=vec![a.clone(),b.clone(),c.clone(),a.clone(),missing];
    let owners=db.chunk_books_by_ids(&ids).unwrap();assert_eq!(owners.len(),3);assert_eq!(owners[&c],excluded);
    let chunks=db.get_chunks_by_ids(&ids).unwrap();assert_eq!(chunks.len(),3);assert_eq!(chunks[&a].text,term);assert_eq!(chunks[&a].page_number,7);
    assert!(db.chunk_books_by_ids(&[]).unwrap().is_empty());assert!(db.get_chunks_by_ids(&[]).unwrap().is_empty());
    let mut index=crate::faiss::FaissStore::new(2).unwrap();
    index.add(&[1.0,0.0,0.0,1.0,1.0,0.0],&[a.clone(),b.clone(),c.clone()]).unwrap();
    let q=RetrievalQuery{text:term,vector:Some(vec![1.0,0.0]),allowed_book_ids:[book.clone()].into_iter().collect(),top_k:50,vector_ranked_chunk_ids:vec![]};
    let engine=GlobalFaissMysqlHybridRetriever{db:&db,index:&index};
    let results=engine.retrieve_candidates(&q).unwrap();
    assert_eq!(results.len(),2);assert_eq!(results[0].chunk_id,a);assert_eq!(results[0].score_ppm,1_000_000);assert_eq!(results[1].chunk_id,b);
    let hydrated=db.get_chunks_by_ids(&results.iter().map(|r|r.chunk_id.clone()).collect::<Vec<_>>()).unwrap();
    assert_eq!(hydrated.len(),2);assert!(hydrated.values().all(|m|m.book_id==book));
    for id in &guard.ids{db.delete_book(id).unwrap();assert!(db.get_book(id).unwrap().is_none());}
    assert!(db.get_chunks_by_ids(&ids).unwrap().is_empty());assert!(db.chunk_books_by_ids(&ids).unwrap().is_empty());
    println!("[PASS] OPT14.4 batch hybrid lookup; [CLEANUP PASS]");
}

impl Mysql{
    pub(crate) fn vector_book_ids(&self)->Result<Vec<String>,String>{
        self.conn()?.query("SELECT DISTINCT c.book_id FROM knowledge_vectors v JOIN knowledge_chunks c ON c.id=v.chunk_id").map_err(|e|e.to_string())
    }
    pub(crate) fn save_embedding_settings(&self,pairs:Vec<(&str,String)>,pending:&str)->Result<(),String>{
        let mut conn=self.conn()?;
        let mut tx=conn.start_transaction(mysql::TxOpts::default()).map_err(|e|e.to_string())?;
        for (k,v) in pairs.into_iter().chain(std::iter::once(("embedding_reindex_pending",pending.to_owned()))){
            tx.exec_drop("INSERT INTO knowledge_settings (`key`,`value`) VALUES (?,?) ON DUPLICATE KEY UPDATE `value`=VALUES(`value`), updated_at=CURRENT_TIMESTAMP",(k,v)).map_err(|e|e.to_string())?;
        }
        tx.commit().map_err(|e|e.to_string())
    }
}

#[cfg(test)]
pub(crate) fn with_opt15_3_isolated_database<F>(run:F)
where F:FnOnce(std::sync::Arc<Mysql>){
    // Never change the configured database: global retrieval spans every active book.
    let original=Mysql::new().expect("connect to configured MySQL");
    let mut admin=original.conn().unwrap();
    type SettingsSnapshot=Vec<(String,String,String)>;
    let snapshot_sql="SELECT `key`,`value`,CAST(updated_at AS CHAR) FROM knowledge_settings ORDER BY BINARY `key`";
    let before:SettingsSnapshot=admin.query(snapshot_sql).unwrap();
    let name=format!("madar_opt15_3_{}",simple_uuid().replace("-",""));
    assert!(name.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'));
    admin.query_drop(format!("CREATE DATABASE `{}` CHARACTER SET utf8mb4",name)).expect("test requires CREATE/DROP DATABASE privileges");
    let outcome=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||{
        let opts=mysql::Opts::from_url(&db_config_from_env().unwrap()).unwrap();
        let opts=mysql::OptsBuilder::from_opts(opts).db_name(Some(name.clone()));
        let db=std::sync::Arc::new(Mysql{pool:Pool::new(opts).unwrap()});
        db.init_schema().unwrap();
        let restore=||->Result<(),String>{
            let mut conn=db.conn()?;
            let mut tx=conn.start_transaction(mysql::TxOpts::default()).map_err(|e|e.to_string())?;
            tx.query_drop("DELETE FROM knowledge_settings").map_err(|e|e.to_string())?;
            for (key,value,stamp) in &before{
                tx.exec_drop("INSERT INTO knowledge_settings (`key`,`value`,updated_at) VALUES (?,?,?)",(key,value,stamp)).map_err(|e|e.to_string())?;
            }
            tx.commit().map_err(|e|e.to_string())?;
            let after:SettingsSnapshot=conn.query(snapshot_sql).map_err(|e|e.to_string())?;
            if after!=before{return Err("settings snapshot mismatch".into());}
            Ok(())
        };
        restore().expect("seed isolated settings snapshot");
        let result=std::panic::catch_unwind(std::panic::AssertUnwindSafe(||run(db.clone())));
        restore().expect("restore exact isolated settings snapshot");
        if let Err(payload)=result{std::panic::resume_unwind(payload);}
    }));
    // The isolated pool has been dropped before dropping its schema, even on unwind.
    admin.query_drop(format!("DROP DATABASE `{}`",name)).expect("drop isolated test database");
    let exists:Option<u64>=admin.exec_first("SELECT COUNT(*) FROM information_schema.SCHEMATA WHERE SCHEMA_NAME=?",&(name,)).unwrap();
    assert_eq!(exists,Some(0));
    let after:SettingsSnapshot=admin.query(snapshot_sql).unwrap();
    assert_eq!(before,after,"configured database settings must remain untouched");
    println!("[CLEANUP PASS] isolated schema removed; original knowledge_settings unchanged");
    if let Err(payload)=outcome{std::panic::resume_unwind(payload);}
}

/// One `model_registry` row as exposed by the read-only status endpoint.
#[derive(Clone,Debug)]
pub struct ModelRegistryRow{
    pub version_tag:String,pub track:String,pub base_model:String,pub parent_version_tag:Option<String>,
    pub weights_path:String,pub gguf_path:String,pub dataset_digest:String,pub sample_count:u64,pub lang_mix_json:String,
    pub weights_sha256:Option<String>,pub gguf_sha256:Option<String>,pub weights_bytes:Option<u64>,pub gguf_bytes:Option<u64>,
    pub eval_score_ppm:Option<u32>,pub reasoning_score_ppm:Option<u32>,
    pub eval_fa_ppm:Option<u32>,pub eval_en_ppm:Option<u32>,pub eval_ar_ppm:Option<u32>,
    pub reasoning_fa_ppm:Option<u32>,pub reasoning_en_ppm:Option<u32>,pub reasoning_ar_ppm:Option<u32>,
    pub evaluator_id:Option<String>,pub eval_set_digest:Option<String>,
    pub status:String,pub created_at:String,pub activated_at:Option<String>,
}
fn resolve_artifact_path(p:&str)->std::path::PathBuf{
    let path=std::path::PathBuf::from(p);
    if path.is_absolute()||path.exists(){path}else{crate::project_root().join(path)}
}
fn verify_artifact_pair(weights_path:&str,gguf_path:&str,weights_sha256:&str,gguf_sha256:&str,weights_bytes:u64,gguf_bytes:u64)->Result<(),String>{
    crate::model_evolution::verify_artifact_file(&resolve_artifact_path(weights_path),weights_sha256,weights_bytes)?;
    crate::model_evolution::verify_artifact_file(&resolve_artifact_path(gguf_path),gguf_sha256,gguf_bytes)
}
fn scored_evaluation(global:crate::model_evolution::QualityScores,eval_fa:Option<u32>,eval_en:Option<u32>,eval_ar:Option<u32>,reasoning_fa:Option<u32>,reasoning_en:Option<u32>,reasoning_ar:Option<u32>)->crate::model_evolution::ScoredEvaluation{
    use crate::model_evolution::{LanguageScores,ScoredEvaluation};
    let lang=|fa:Option<u32>,en:Option<u32>,ar:Option<u32>|match (fa,en,ar){
        (Some(fa_af_ppm),Some(en_ppm),Some(ar_ppm))=>Some(LanguageScores{fa_af_ppm,en_ppm,ar_ppm}),
        _=>None,
    };
    ScoredEvaluation{global,eval_by_lang:lang(eval_fa,eval_en,eval_ar),reasoning_by_lang:lang(reasoning_fa,reasoning_en,reasoning_ar)}
}

impl Mysql{
    pub(crate) fn register_model_version(&self,v:&crate::model_evolution::ModelVersion)->Result<(),String>{
        if !v.validate(){return Err("invalid model registry metadata".into());}
        // Step 2, R2: a version whose weight/GGUF files do not exist (or whose
        // size/hash differs from the record) is never entered into the registry.
        verify_artifact_pair(&v.weights_path,&v.gguf_path,&v.weights_sha256,&v.gguf_sha256,v.weights_bytes,v.gguf_bytes)?;
        self.conn()?.exec_drop("INSERT INTO model_registry (version_tag,track,base_model,parent_version_tag,weights_path,gguf_path,dataset_digest,sample_count,lang_mix_json,weights_sha256,gguf_sha256,weights_bytes,gguf_bytes,status,heartbeat_at) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,'training',CURRENT_TIMESTAMP(6))",
            (&v.version_tag,v.track.label(),&v.base_model,&v.parent_version_tag,&v.weights_path,&v.gguf_path,&v.dataset_digest,v.sample_count,v.lang_mix.json(),&v.weights_sha256,&v.gguf_sha256,v.weights_bytes,v.gguf_bytes)).map_err(|e|e.to_string())
    }
    /// Register with digest/sample-count/language-mix locked to a real export
    /// (Step 2, R5): caller claims that disagree with `DatasetStats` cannot land.
    pub(crate) fn register_model_version_for_dataset(&self,v:&crate::model_evolution::ModelVersion,stats:&crate::model_evolution::DatasetStats)->Result<(),String>{
        let mut locked=v.clone();
        locked.lock_to_dataset(stats)?;
        if !locked.validate(){return Err("invalid model registry metadata".into());}
        self.register_model_version(&locked)
    }
    /// Next `madar-vNNN-<date>` tag from the registry contents (Step 2, R6).
    pub(crate) fn allocate_model_version_tag(&self,yyyymmdd:&str)->Result<String,String>{
        let tags:Vec<String>=self.conn()?.query("SELECT version_tag FROM model_registry ORDER BY BINARY version_tag").map_err(|e|e.to_string())?;
        let seq=crate::model_evolution::next_version_seq(&tags).ok_or("version sequence exhausted")?;
        crate::model_evolution::build_madar_version_tag(seq,yyyymmdd).map_err(|e|e.to_string())
    }
    pub(crate) fn record_model_evaluation(&self,tag:&str,ev:&crate::model_evolution::ModelEvaluation)->Result<(),String>{
        if !crate::model_evolution::valid_version_tag(tag)||!ev.valid(){return Err("invalid evaluation".into());}
        let s=ev.scores;
        let mut conn=self.conn()?;
        conn.exec_drop("UPDATE model_registry SET status='evaluating',eval_score_ppm=?,reasoning_score_ppm=?,eval_fa_ppm=?,eval_en_ppm=?,eval_ar_ppm=?,reasoning_fa_ppm=?,reasoning_en_ppm=?,reasoning_ar_ppm=?,evaluator_id=?,eval_set_digest=?,heartbeat_at=CURRENT_TIMESTAMP(6),failure_reason=NULL WHERE version_tag=? AND status='training'",
            (s.eval,s.reasoning,ev.eval_by_lang.fa_af_ppm,ev.eval_by_lang.en_ppm,ev.eval_by_lang.ar_ppm,ev.reasoning_by_lang.fa_af_ppm,ev.reasoning_by_lang.en_ppm,ev.reasoning_by_lang.ar_ppm,&ev.evaluator_id,&ev.eval_set_digest,tag)).map_err(|e|e.to_string())?;
        if conn.affected_rows()!=1{return Err("version not in training state".into());}Ok(())
    }
    pub(crate) fn touch_model_version(&self,tag:&str)->Result<(),String>{
        if !crate::model_evolution::valid_version_tag(tag){return Err("invalid version tag".into());}
        let mut conn=self.conn()?;
        conn.exec_drop("UPDATE model_registry SET heartbeat_at=CURRENT_TIMESTAMP(6) WHERE version_tag=? AND status IN ('training','evaluating')",(tag,)).map_err(|e|e.to_string())?;
        if conn.affected_rows()!=1{return Err("version not in training/evaluating state".into());}Ok(())
    }
    pub(crate) fn reject_model_version(&self,tag:&str,reason:&str)->Result<(),String>{
        if !crate::model_evolution::valid_version_tag(tag)||reason.trim().is_empty()||reason.chars().count()>500||reason.chars().any(char::is_control){return Err("invalid rejection".into());}
        let mut conn=self.conn()?;
        conn.exec_drop("UPDATE model_registry SET status='rejected',failure_reason=? WHERE version_tag=? AND status IN ('training','evaluating')",(reason.trim(),tag)).map_err(|e|e.to_string())?;
        if conn.affected_rows()!=1{return Err("version not in training/evaluating state".into());}Ok(())
    }
    /// Orphan cleanup (Step 2, R6): a `training` row whose heartbeat is older
    /// than `max_age_secs` (or absent past that age) can never promote; it is
    /// moved to `rejected` instead of lingering forever.
    pub(crate) fn expire_stale_model_versions(&self,max_age_secs:u64)->Result<u64,String>{
        if max_age_secs==0{return Err("invalid staleness window".into());}
        let mut conn=self.conn()?;
        conn.exec_drop(format!("UPDATE model_registry SET status='rejected',failure_reason='stale heartbeat' WHERE status='training' AND created_at < CURRENT_TIMESTAMP(6) - INTERVAL {max_age_secs} SECOND AND (heartbeat_at IS NULL OR heartbeat_at < CURRENT_TIMESTAMP(6) - INTERVAL {max_age_secs} SECOND)"),()).map_err(|e|e.to_string())?;
        Ok(conn.affected_rows())
    }
    pub(crate) fn promote_or_rollback_model_version(&self,tag:&str)->Result<crate::model_evolution::Promotion,String>{
        use crate::model_evolution::{QualityScores,Promotion,promote_or_rollback_scores,valid_version_tag};
        if !valid_version_tag(tag){return Err("invalid version tag".into());}
        // Re-verify artifact files/hashes before any state change (R2). A
        // tampered or deleted artifact rejects the candidate outright.
        let artifacts:Option<(String,String,String,String,u64,u64,String)>=self.conn()?.exec_first("SELECT weights_path,gguf_path,COALESCE(weights_sha256,''),COALESCE(gguf_sha256,''),COALESCE(weights_bytes,0),COALESCE(gguf_bytes,0),track FROM model_registry WHERE version_tag=?",(tag,)).map_err(|e|e.to_string())?;
        let Some((weights_path,gguf_path,weights_sha,gguf_sha,weights_bytes,gguf_bytes,_track))=artifacts else {return Err("candidate not found".into());};
        if let Err(reason)=verify_artifact_pair(&weights_path,&gguf_path,&weights_sha,&gguf_sha,weights_bytes,gguf_bytes){
            let short: String = reason.chars().take(500).collect();
            if let Ok(mut conn)=self.conn(){let _=conn.exec_drop("UPDATE model_registry SET status='rejected',failure_reason=? WHERE version_tag=? AND status IN ('training','evaluating')",(&short,tag));}
            return Err(reason);
        }
        let mut conn=self.conn()?;
        let mut tx=conn.start_transaction(mysql::TxOpts::default()).map_err(|e|e.to_string())?;
        let gate:Option<u8>=tx.query_first("SELECT id FROM model_registry_gate WHERE id=1 FOR UPDATE").map_err(|e|e.to_string())?;
        if gate!=Some(1){return Err("missing registry gate".into());}
        let candidate:Option<(u32,u32,Option<String>,String,String,Option<u32>,Option<u32>,Option<u32>,Option<u32>,Option<u32>,Option<u32>)>=tx.exec_first("SELECT eval_score_ppm,reasoning_score_ppm,parent_version_tag,track,base_model,eval_fa_ppm,eval_en_ppm,eval_ar_ppm,reasoning_fa_ppm,reasoning_en_ppm,reasoning_ar_ppm FROM model_registry WHERE version_tag=? AND status='evaluating' AND eval_score_ppm IS NOT NULL AND reasoning_score_ppm IS NOT NULL FOR UPDATE",(tag,)).map_err(|e|e.to_string())?;
        let (eval,reasoning,parent,track,base_model,c_eval_fa,c_eval_en,c_eval_ar,c_reasoning_fa,c_reasoning_en,c_reasoning_ar)=candidate.ok_or("candidate not evaluated")?;
        // Per-track active version (Step 2, R1): promoting a nightly LoRA must
        // never retire the weekly full model, and vice versa.
        let active:Option<(String,u32,u32,Option<u32>,Option<u32>,Option<u32>,Option<u32>,Option<u32>,Option<u32>,String)>=tx.query_first("SELECT version_tag,eval_score_ppm,reasoning_score_ppm,eval_fa_ppm,eval_en_ppm,eval_ar_ppm,reasoning_fa_ppm,reasoning_en_ppm,reasoning_ar_ppm,base_model FROM model_registry WHERE status='active' AND track=? FOR UPDATE",&track).map_err(|e|e.to_string())?;
        if parent.as_deref()!=active.as_ref().map(|a|a.0.as_str()){return Err("candidate parent is not current active version for its track".into());}
        if active.as_ref().is_some_and(|a|a.9!=base_model){return Err("candidate base model differs from active version".into());}
        // Independent per-language gate (master plan sections 32/35): compare
        // fa-AF/en/ar eval+reasoning too when both rows are complete.
        let candidate_scores=scored_evaluation(QualityScores{eval,reasoning},c_eval_fa,c_eval_en,c_eval_ar,c_reasoning_fa,c_reasoning_en,c_reasoning_ar);
        let active_scores=active.as_ref().map(|a|scored_evaluation(QualityScores{eval:a.1,reasoning:a.2},a.3,a.4,a.5,a.6,a.7,a.8));
        let decision=promote_or_rollback_scores(&candidate_scores,active_scores.as_ref())?;
        match decision{
            Promotion::RolledBack=>tx.exec_drop("UPDATE model_registry SET status='rolled_back' WHERE version_tag=?",(tag,)).map_err(|e|e.to_string())?,
            Promotion::Active=>{
                if let Some((old,_,_,_,_,_,_,_,_,_))=active{tx.exec_drop("UPDATE model_registry SET status='rolled_back' WHERE version_tag=? AND track=?",(old,&track)).map_err(|e|e.to_string())?;}
                tx.exec_drop("UPDATE model_registry SET status='active',activated_at=CURRENT_TIMESTAMP(6),heartbeat_at=CURRENT_TIMESTAMP(6) WHERE version_tag=?",(tag,)).map_err(|e|e.to_string())?;
            }
        }
        tx.commit().map_err(|e|e.to_string())?;Ok(decision)
    }
    pub(crate) fn list_model_versions(&self,limit:u32)->Result<Vec<ModelRegistryRow>,String>{
        let limit=limit.min(500);
        let rows:Vec<(String,String,String,Option<String>,String,String,String,u64,String,Option<String>,Option<String>,Option<u64>,Option<u64>,Option<u32>,Option<u32>,Option<u32>,Option<u32>,Option<u32>,Option<u32>,Option<u32>,Option<u32>,Option<String>,Option<String>,String,String,Option<String>)>=self.conn()?
            .exec("SELECT version_tag,track,base_model,parent_version_tag,weights_path,gguf_path,dataset_digest,sample_count,CAST(lang_mix_json AS CHAR),weights_sha256,gguf_sha256,weights_bytes,gguf_bytes,eval_score_ppm,reasoning_score_ppm,eval_fa_ppm,eval_en_ppm,eval_ar_ppm,reasoning_fa_ppm,reasoning_en_ppm,reasoning_ar_ppm,evaluator_id,eval_set_digest,status,CAST(created_at AS CHAR),CAST(activated_at AS CHAR) FROM model_registry ORDER BY created_at DESC,version_tag DESC LIMIT ?",(u64::from(limit),))
            .map_err(|e|e.to_string())?;
        Ok(rows.into_iter().map(|r|ModelRegistryRow{
            version_tag:r.0,track:r.1,base_model:r.2,parent_version_tag:r.3,weights_path:r.4,gguf_path:r.5,
            dataset_digest:r.6,sample_count:r.7,lang_mix_json:r.8,weights_sha256:r.9,gguf_sha256:r.10,
            weights_bytes:r.11,gguf_bytes:r.12,eval_score_ppm:r.13,reasoning_score_ppm:r.14,
            eval_fa_ppm:r.15,eval_en_ppm:r.16,eval_ar_ppm:r.17,reasoning_fa_ppm:r.18,reasoning_en_ppm:r.19,reasoning_ar_ppm:r.20,
            evaluator_id:r.21,eval_set_digest:r.22,status:r.23,created_at:r.24,activated_at:r.25,
        }).collect())
    }
    /// Idle-gate configuration from `evolution.*` KV settings (Step 1, C2).
    pub(crate) fn evolution_config(&self)->Result<crate::model_evolution::IdleEvolutionConfig,String>{
        let rows:Vec<(String,String)>=self.conn()?.exec("SELECT `key`,`value` FROM knowledge_settings WHERE `key` LIKE 'evolution.%'",()).map_err(|e|e.to_string())?;
        let kv:std::collections::BTreeMap<String,String>=rows.into_iter().collect();
        crate::model_evolution::IdleEvolutionConfig::from_kv(&kv)
    }
    fn evolution_eligible_count(&self,track:crate::model_evolution::Track)->Result<u64,String>{
        use crate::model_evolution::Track;
        let sql=match track{
            Track::WeeklyBooks=>"SELECT COUNT(*) FROM knowledge_chunks k JOIN knowledge_books b ON b.id=k.book_id WHERE b.is_active=TRUE AND b.status='indexed'",
            Track::NightlyExperience=>NIGHTLY_ELIGIBLE_COUNT_SQL,
        };
        let count:Option<u64>=self.conn()?.query_first(sql).map_err(|e|e.to_string())?;
        Ok(count.unwrap_or(0))
    }
    /// Samples that became eligible since the last successful export of this
    /// track (Step 1, C3c): the baseline is persisted in KV at export time.
    pub(crate) fn count_evolution_new_samples(&self,track:crate::model_evolution::Track)->Result<u64,String>{
        let current=self.evolution_eligible_count(track)?;
        let key=format!("evolution.{}.eligible_baseline",track.label());
        let baseline=match self.get_setting(&key)?{
            None=>0,
            Some(v)=>v.trim().parse::<u64>().map_err(|_|"invalid evolution baseline setting")?,
        };
        Ok(current.saturating_sub(baseline))
    }
    /// Persist one track's target language mix (master plan section 33):
    /// independent per track, stored in MySQL KV, validated before writing.
    /// The caller (token-gated core route behind the staff Django proxy)
    /// re-reads `evolution_config()` afterwards; a bad sum never lands.
    pub(crate) fn set_evolution_language_target(&self,track:crate::model_evolution::Track,mix:crate::model_evolution::LanguageMix)->Result<(),String>{
        if !mix.validate(){return Err("language target must sum to 1000000 ppm".into());}
        let prefix=format!("evolution.{}.lang",track.label());
        self.set_setting(&format!("{prefix}_fa_af_ppm"),&mix.fa_af_ppm.to_string())?;
        self.set_setting(&format!("{prefix}_en_ppm"),&mix.en_ppm.to_string())?;
        self.set_setting(&format!("{prefix}_ar_ppm"),&mix.ar_ppm.to_string())
    }
    /// Persist validated evolution scalar settings (KV keys under
    /// `evolution.*`). Validation happens in the token-gated route before
    /// any write, so a bad value can never partially land here.
    pub(crate) fn set_evolution_settings(&self,entries:&[(String,String)])->Result<(),String>{
        for (key,value) in entries{self.set_setting(key,value)?;}
        Ok(())
    }
}

const NIGHTLY_ELIGIBLE_COUNT_SQL:&str=r#"SELECT COUNT(*) FROM fast_aq_entries a
            WHERE a.status='approved' AND a.approved_at IS NOT NULL AND TRIM(COALESCE(a.approved_by,''))<>''
            AND JSON_TYPE(a.evidence_json)='ARRAY' AND JSON_LENGTH(a.evidence_json)>0
            AND NOT EXISTS (SELECT 1 FROM JSON_TABLE(a.evidence_json,'$[*]' COLUMNS (book_id VARCHAR(255) PATH '$' NULL ON ERROR)) j
              LEFT JOIN knowledge_books b ON BINARY b.id=BINARY j.book_id
              WHERE b.id IS NULL OR b.is_active=FALSE OR b.status<>'indexed' OR b.updated_at>=a.approved_at OR b.indexed_at IS NULL OR b.indexed_at>=a.approved_at)"#;

impl Mysql{
    fn export_evolution_dataset(&self,dir:&std::path::Path,weekly:bool)->Result<crate::model_evolution::DatasetStats,String>{
        use crate::model_evolution::{DatasetInput,DatasetWriter,GroupInfo,Track,book_line,experience_line_with_reasoning,language_bucket,plan_targeted_split};
        let track=if weekly{Track::WeeklyBooks}else{Track::NightlyExperience};
        // Target mix + rotation salt are read before the snapshot: the
        // per-track language target (master plan section 33) steers group
        // selection, and the persisted export sequence rotates that
        // selection between exports so excluded groups are not lost forever.
        let config=self.evolution_config()?;
        let target=config.lang_mix(track);
        let seq_key=format!("evolution.{}.export_seq",track.label());
        let salt:u64=match self.get_setting(&seq_key)?{
            None=>0,
            Some(v)=>v.trim().parse().map_err(|_|"invalid evolution export sequence")?,
        };
        let mut conn=self.conn()?;
        let mut tx=conn.start_transaction(mysql::TxOpts::default().set_isolation_level(Some(mysql::IsolationLevel::RepeatableRead))).map_err(|e|e.to_string())?;
        // Pass 1: per-group counts for the deterministic group-wise split
        // (weekly = book, nightly = question). No row payloads are loaded here.
        let group_sql=if weekly{
            "SELECT BINARY b.id,COALESCE(b.language,''),COUNT(*) FROM knowledge_chunks k JOIN knowledge_books b ON b.id=k.book_id WHERE b.is_active=TRUE AND b.status='indexed' GROUP BY BINARY b.id,COALESCE(b.language,'') ORDER BY BINARY b.id"
        }else{
            r#"SELECT BINARY a.question,BINARY a.language,COUNT(*) FROM fast_aq_entries a
            WHERE a.status='approved' AND a.approved_at IS NOT NULL AND TRIM(COALESCE(a.approved_by,''))<>''
            AND JSON_TYPE(a.evidence_json)='ARRAY' AND JSON_LENGTH(a.evidence_json)>0
            AND NOT EXISTS (SELECT 1 FROM JSON_TABLE(a.evidence_json,'$[*]' COLUMNS (book_id VARCHAR(255) PATH '$' NULL ON ERROR)) j
              LEFT JOIN knowledge_books b ON BINARY b.id=BINARY j.book_id
              WHERE b.id IS NULL OR b.is_active=FALSE OR b.status<>'indexed' OR b.updated_at>=a.approved_at OR b.indexed_at IS NULL OR b.indexed_at>=a.approved_at)
            GROUP BY BINARY a.question,BINARY a.language ORDER BY BINARY a.question,BINARY a.language"#
        };
        let group_rows:Vec<(String,String,u64)>=tx.query(group_sql).map_err(|e|e.to_string())?;
        let group_infos:Vec<GroupInfo>=if weekly{
            group_rows.into_iter().map(|(group,language,rows)|GroupInfo{group,language:language_bucket(&language).to_owned(),rows}).collect()
        }else{
            // One question may carry entries in several languages; its group
            // language is the bucket with the most rows (ties: smallest name).
            let mut by_question:std::collections::BTreeMap<String,std::collections::BTreeMap<String,u64>>=std::collections::BTreeMap::new();
            for (question,language,rows) in group_rows{
                *by_question.entry(question).or_default().entry(language_bucket(&language).to_owned()).or_insert(0)+=rows;
            }
            by_question.into_iter().map(|(group,by_lang)|{
                let language=by_lang.iter().max_by(|a,b|a.1.cmp(b.1).then_with(||b.0.cmp(a.0))).map(|(l,_)|l.clone()).unwrap_or_else(||"unknown".to_owned());
                let rows:u64=by_lang.values().sum();
                GroupInfo{group,language,rows}
            }).collect()
        };
        let plan=plan_targeted_split(&group_infos,target,salt)?;
        let mut writer=DatasetWriter::new(dir,track.label(),plan.eval,plan.skipped,target,salt)?;
        // Pass 2: stream rows in deterministic group order, shape them, dedup
        // and hash in Rust. The snapshot transaction stays open for a
        // consistent export but no per-row database round-trip happens.
        let row_sql=if weekly{
            "SELECT BINARY b.id,k.text,COALESCE(b.language,'') FROM knowledge_chunks k JOIN knowledge_books b ON b.id=k.book_id WHERE b.is_active=TRUE AND b.status='indexed' ORDER BY BINARY b.id,BINARY k.id"
        }else{
            r#"SELECT a.question,a.answer,COALESCE(a.reasoning_path,''),a.language FROM fast_aq_entries a
            WHERE a.status='approved' AND a.approved_at IS NOT NULL AND TRIM(COALESCE(a.approved_by,''))<>''
            AND JSON_TYPE(a.evidence_json)='ARRAY' AND JSON_LENGTH(a.evidence_json)>0
            AND NOT EXISTS (SELECT 1 FROM JSON_TABLE(a.evidence_json,'$[*]' COLUMNS (book_id VARCHAR(255) PATH '$' NULL ON ERROR)) j
              LEFT JOIN knowledge_books b ON BINARY b.id=BINARY j.book_id
              WHERE b.id IS NULL OR b.is_active=FALSE OR b.status<>'indexed' OR b.updated_at>=a.approved_at OR b.indexed_at IS NULL OR b.indexed_at>=a.approved_at)
            ORDER BY BINARY a.question,BINARY a.id"#
        };
        let mut eligible_rows=0usize;
        {
            let result=tx.query_iter(row_sql).map_err(|e|e.to_string())?;
            for row in result{
                let row=row.map_err(|e|e.to_string())?;
                eligible_rows+=1;
                let (line,lang,group,has_reasoning)=if weekly{
                    let (group,text,lang):(String,String,String)=mysql::from_row_opt(row).map_err(|e|e.to_string())?;
                    (book_line(&text),lang,group,false)
                }else{
                    let (question,answer,reasoning,lang):(String,String,String,String)=mysql::from_row_opt(row).map_err(|e|e.to_string())?;
                    let line=experience_line_with_reasoning(&question,Some(&reasoning),&answer);
                    let has_reasoning=line.as_deref().is_some_and(|l|l.contains("Reasoning:\n"));
                    (line,lang,question,has_reasoning)
                };
                if let Some(line)=line{
                    writer.write(&DatasetInput{line,language:language_bucket(&lang).to_owned(),group,has_reasoning})?;
                }
            }
        }
        let scanned=eligible_rows;
        tx.commit().map_err(|e|e.to_string())?;
        let stats=writer.finish(track.label())?;
        // Persist the eligible-sample baseline only after a fully written
        // export, so the idle gate counts genuinely new samples (Step 1).
        self.set_setting(&format!("evolution.{}.eligible_baseline",track.label()),&scanned.to_string())
            .map_err(|e|format!("export written but baseline update failed: {e}"))?;
        self.set_setting(&seq_key,&(salt+1).to_string())
            .map_err(|e|format!("export written but export-sequence update failed: {e}"))?;
        Ok(stats)
    }
    pub(crate) fn export_weekly_books_dataset(&self,dir:&std::path::Path)->Result<crate::model_evolution::DatasetStats,String>{self.export_evolution_dataset(dir,true)}
    pub(crate) fn export_nightly_experience_dataset(&self,dir:&std::path::Path)->Result<crate::model_evolution::DatasetStats,String>{self.export_evolution_dataset(dir,false)}
}
#[test]
#[ignore = "Requires live MySQL and CREATE/DROP DATABASE privileges; run alone"]
fn opt16_2_live_model_registry_and_dataset_export(){
    use crate::model_evolution::*;
    with_opt15_3_isolated_database(|db|{
        let root=std::env::temp_dir().join(format!("madar-opt16-2-{}",simple_uuid()));
        std::fs::create_dir(&root).unwrap();
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
        let guard=Cleanup(root.clone());
        let mut conn=db.conn().unwrap();
        let mut book=String::new();
        for i in 0..20{
            let body=format!("Fixture sample {} contains sufficient text for deterministic dataset export.",i);
            let book_i=simple_uuid();
            if i==0{book=book_i.clone();}
            conn.exec_drop("INSERT INTO knowledge_books(id,title,language,status,indexed_at,updated_at) VALUES (?,'fixture','en','indexed','2020-01-01','2020-01-01')",(&book_i,)).unwrap();
            conn.exec_drop("INSERT INTO knowledge_chunks(id,book_id,chunk_index,text) VALUES (?,?,?,?)",(simple_uuid(),&book_i,i,&body)).unwrap();
            conn.exec_drop("INSERT INTO fast_aq_entries(id,question,answer,language,status,evidence_json,approved_by,approved_at) VALUES (?,?,?,'en','approved',?,'fixture','2021-01-01')",(simple_uuid(),format!("Question {}",i),body,format!("[\"{}\"]",book))).unwrap();
        }
        let a=db.export_weekly_books_dataset(&root.join("weekly")).unwrap();
        let b=db.export_nightly_experience_dataset(&root.join("nightly")).unwrap();
        for s in [&a,&b]{assert_eq!((s.sample_count,s.train_count,s.eval_count),(20,19,1));assert_eq!(s.languages["en"],20);assert_eq!(s.sha256.len(),64);assert!(s.train_path.exists()&&s.eval_path.exists());}
        assert_eq!(b.reasoning_count,0,"fixture Fast-A&Q rows carry no reasoning path (honest D5 state)");
        assert!(root.join("weekly").join("dataset_info.json").exists());
        assert_eq!(db.count_evolution_new_samples(Track::WeeklyBooks).unwrap(),0,"export must persist the eligible baseline");
        let weights_path=root.join("weights.bin");std::fs::write(&weights_path,"fixture-weights").unwrap();
        let gguf_path=root.join("model.gguf");std::fs::write(&gguf_path,"fixture-gguf").unwrap();
        let weights_sha=sha256_hex(b"fixture-weights");
        let gguf_sha=sha256_hex(b"fixture-gguf");
        let tag=build_madar_version_tag(1,"20261225").unwrap();
        let nightly_tag=build_madar_version_tag(2,"20261225").unwrap();
        let next=build_madar_version_tag(3,"20261225").unwrap();
        let version=|tag:String,track:Track,parent:Option<String>,stats:&DatasetStats|{
            let mut v=ModelVersion{version_tag:tag,track,base_model:DEFAULT_BASE_MODEL.into(),parent_version_tag:parent,
                weights_path:weights_path.to_string_lossy().into_owned(),gguf_path:gguf_path.to_string_lossy().into_owned(),
                dataset_digest:String::new(),sample_count:1,lang_mix:LanguageMix::default(),
                weights_sha256:weights_sha.clone(),gguf_sha256:gguf_sha.clone(),weights_bytes:15,gguf_bytes:12};
            v.lock_to_dataset(stats).unwrap();
            v
        };
        let evaluation=|scores:QualityScores|ModelEvaluation{scores,
            eval_by_lang:LanguageScores{fa_af_ppm:0,en_ppm:scores.eval,ar_ppm:0},
            reasoning_by_lang:LanguageScores{fa_af_ppm:0,en_ppm:scores.reasoning,ar_ppm:0},
            evaluator_id:"opt16-2-fixture".into(),eval_set_digest:sha256_hex(b"fixed-eval-fixture")};
        db.register_model_version_for_dataset(&version(tag.clone(),Track::WeeklyBooks,None,&a),&a).unwrap();
        db.record_model_evaluation(&tag,&evaluation(QualityScores{eval:800000,reasoning:800000})).unwrap();
        assert_eq!(db.promote_or_rollback_model_version(&tag).unwrap(),Promotion::Active);
        db.register_model_version_for_dataset(&version(nightly_tag.clone(),Track::NightlyExperience,None,&b),&b).unwrap();
        db.record_model_evaluation(&nightly_tag,&evaluation(QualityScores{eval:900000,reasoning:900000})).unwrap();
        assert_eq!(db.promote_or_rollback_model_version(&nightly_tag).unwrap(),Promotion::Active,"nightly promotion must not depend on the weekly active version");
        db.register_model_version_for_dataset(&version(next.clone(),Track::WeeklyBooks,Some(tag.clone()),&a),&a).unwrap();
        db.record_model_evaluation(&next,&evaluation(QualityScores{eval:799999,reasoning:900000})).unwrap();
        assert_eq!(db.promote_or_rollback_model_version(&next).unwrap(),Promotion::RolledBack);
        let active_weekly:Option<String>=conn.query_first("SELECT version_tag FROM model_registry WHERE status='active' AND track='weekly_books'").unwrap();assert_eq!(active_weekly,Some(tag.clone()));
        let active_nightly:Option<String>=conn.query_first("SELECT version_tag FROM model_registry WHERE status='active' AND track='nightly_experience'").unwrap();assert_eq!(active_nightly,Some(nightly_tag));
        let status:Option<String>=conn.exec_first("SELECT status FROM model_registry WHERE version_tag=?",(next,)).unwrap();assert_eq!(status.as_deref(),Some("rolled_back"));
        drop(conn);std::fs::remove_dir_all(&root).unwrap();assert!(!root.exists());drop(guard);
        println!("[PASS] OPT16.2 registry and both dataset exports; [CLEANUP PASS] files");
    });
}
