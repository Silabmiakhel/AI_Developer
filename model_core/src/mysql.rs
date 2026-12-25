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
        let mut conn = self.conn()?;
        let mut tx = conn.start_transaction(mysql::TxOpts::default()).map_err(|e| e.to_string())?;
        let old: Option<bool> = tx.exec_first("SELECT is_active FROM knowledge_books WHERE id=? FOR UPDATE", (id,)).map_err(|e| e.to_string())?;
        if let Some(old) = old {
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
        // Child rows use ON DELETE CASCADE; the index file itself is removed by the caller.
        let mut conn = self.conn()?;
        conn.exec_drop("DELETE FROM knowledge_books WHERE id = ?", (id,))
            .map_err(|e| format!("delete_book: {}", e))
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
        let mut conn = self.conn()?;
        conn.exec_drop("DELETE FROM knowledge_chunks WHERE book_id = ?", (book_id,))
            .map_err(|e| format!("clear_book_chunks: {}", e))?;
        conn.exec_drop(
            "UPDATE knowledge_books SET total_chunks = 0, total_vectors = 0,
             indexed_at = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
            (book_id,),
        )
        .map_err(|e| format!("reset_book_counts: {}", e))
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
        let mut conn = self.conn()?;
        conn.exec_drop(
            "UPDATE knowledge_books SET content_hash = ?, embedding_model = ?,
             embedding_version = ?, updated_at = CURRENT_TIMESTAMP WHERE id = ?",
            (hash, model, version, id),
        ).map_err(|e| format!("set_content_hash: {}", e))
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
        let deputy = crate::json::Json::parse(&crate::deputy::settings_json()).unwrap();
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
        assert_eq!(crate::deputy::run_typed_synthesis_cycle(&db,&approval,&selections,900000).unwrap(),json);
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
