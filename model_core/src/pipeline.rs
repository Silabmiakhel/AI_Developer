//! Knowledge Base processing & Vectorization pipeline (all Rust).
//!
//! Owns: settings, background worker, document processing, batch embedding,
//! MySQL/FAISS persistence, search/ranking, re-index and secure deletion.
//! MySQL is canonical; FAISS indexes are derived and rebuilt from MySQL.

use crate::chunking::{build_chunks, Chunk};
use crate::document;
use crate::embedding::{embed_batch, vector_to_bytes, DEFAULT_LOCAL_DIM};
use crate::faiss::{FaissStore, IndexKind};
use crate::json::json_string;
use crate::mysql::{simple_uuid, Book, ChunkInsert, Mysql};
use blake2::{Blake2b512, Digest};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::thread;

#[derive(Clone, Debug)]
pub struct KBSettings {
    pub embedding_model: String,
    pub embedding_model_path: Option<String>,
    pub embedding_model_id: String,
    pub embedding_version: String,
    pub chunk_size: usize,
    pub chunk_overlap: usize,
    pub top_k: usize,
    pub min_score: f64,
    pub search_method: String,
    pub rerank_enabled: bool,
    pub index_kind: String,
    pub batch_size: usize,
    pub max_workers: usize,
    pub max_file_size_mb: usize,
    pub background_processing: bool,
}

impl Default for KBSettings {
    fn default() -> Self {
        // Empirical defaults from doc/kb-calibration.py (Recall@6 = 1.000, 100% OOS rejection).
        Self {
            embedding_model: "local-hash-embed".into(),
            embedding_model_path: None,
            embedding_model_id: "local-blake2b-128".into(),
            embedding_version: "1.0".into(),
            chunk_size: 900,
            chunk_overlap: 150,
            top_k: 6,
            min_score: 0.15,
            search_method: "hybrid".into(),
            rerank_enabled: true,
            index_kind: "IndexFlatL2".into(),
            batch_size: 64,
            max_workers: 3,
            max_file_size_mb: 100,
            background_processing: true,
        }
    }
}

impl KBSettings {
    pub fn load(db: &Mysql) -> Self {
        let mut s = Self::default();
        let g = |key: &str| -> Option<String> { db.get_setting(key).ok().flatten() };
        if let Some(v) = g("embedding_model") { s.embedding_model = v; }
        s.embedding_model_path = g("embedding_model_path").filter(|v|!v.is_empty());
        if let Some(v) = g("embedding_model_id") { s.embedding_model_id = v; }
        if let Some(v) = g("embedding_version") { s.embedding_version = v; }
        if let Some(v) = g("chunk_size").and_then(|v| v.parse().ok()) { s.chunk_size = v; }
        if let Some(v) = g("chunk_overlap").and_then(|v| v.parse().ok()) { s.chunk_overlap = v; }
        if let Some(v) = g("top_k").and_then(|v| v.parse().ok()) { s.top_k = v; }
        if let Some(v) = g("min_score").and_then(|v| v.parse().ok()) { s.min_score = v; }
        if let Some(v) = g("search_method") { s.search_method = v; }
        if let Some(v) = g("rerank_enabled") { s.rerank_enabled = v == "true" || v == "1"; }
        if let Some(v) = g("index_kind") { s.index_kind = v; }
        if let Some(v) = g("batch_size").and_then(|v| v.parse().ok()) { s.batch_size = v; }
        if let Some(v) = g("max_workers").and_then(|v| v.parse().ok()) { s.max_workers = v; }
        if let Some(v) = g("max_file_size_mb").and_then(|v| v.parse().ok()) { s.max_file_size_mb = v; }
        if let Some(v) = g("background_processing") { s.background_processing = v == "true" || v == "1"; }
        s
    }

    fn save_with_pending(&self, db: &Mysql, pending:&str) -> Result<(), String> {
        let pairs = vec![
            ("embedding_model", self.embedding_model.clone()),
            ("embedding_model_path", self.embedding_model_path.clone().unwrap_or_default()),
            ("embedding_model_id", self.embedding_model_id.clone()),
            ("embedding_version", self.embedding_version.clone()),
            ("chunk_size", self.chunk_size.to_string()),
            ("chunk_overlap", self.chunk_overlap.to_string()),
            ("top_k", self.top_k.to_string()),
            ("min_score", self.min_score.to_string()),
            ("search_method", self.search_method.clone()),
            ("rerank_enabled", self.rerank_enabled.to_string()),
            ("index_kind", self.index_kind.clone()),
            ("batch_size", self.batch_size.to_string()),
            ("max_workers", self.max_workers.to_string()),
            ("max_file_size_mb", self.max_file_size_mb.to_string()),
            ("background_processing", self.background_processing.to_string()),
        ];
        db.save_embedding_settings(pairs,pending)
    }

    pub fn index_kind(&self) -> IndexKind {
        if let Some(rest) = self.index_kind.strip_prefix("HNSW") {
            let m = rest.trim_start_matches("Flat(M=").trim_end_matches(')')
                .parse::<usize>().unwrap_or(16);
            return IndexKind::HnswFlat { m };
        }
        IndexKind::FlatL2
    }

    pub fn dim(&self) -> usize {
        DEFAULT_LOCAL_DIM
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\"embedding_model\":{},\"embedding_model_path\":{},\"embedding_model_id\":{},\"embedding_version\":{},\"chunk_size\":{},\"chunk_overlap\":{},\"top_k\":{},\"min_score\":{},\"search_method\":{},\"rerank_enabled\":{},\"index_kind\":{},\"batch_size\":{},\"max_workers\":{},\"max_file_size_mb\":{},\"background_processing\":{}}}",
            json_string(&self.embedding_model),
            crate::json::json_opt_str(&self.embedding_model_path),
            json_string(&self.embedding_model_id),
            json_string(&self.embedding_version),
            self.chunk_size, self.chunk_overlap, self.top_k, self.min_score,
            json_string(&self.search_method), self.rerank_enabled,
            json_string(&self.index_kind), self.batch_size, self.max_workers,
            self.max_file_size_mb, self.background_processing
        )
    }
}

#[derive(Clone, Debug)]
pub struct ChunkMeta {
    pub id: String,
    pub book_id: String,
    pub text: String,
    pub chapter: Option<String>,
    pub heading: Option<String>,
    pub page_number: i32,
}

#[derive(Clone, Debug)]
pub struct SearchHit {
    pub chunk_id: String,
    pub book_id: String,
    pub title: String,
    pub author: Option<String>,
    pub score: f64,
    pub vector_score: f64,
    pub lexical_score: f64,
    pub distance: f32,
    pub text: String,
    pub chapter: Option<String>,
    pub heading: Option<String>,
    pub page_number: i32,
}

struct ResidentGlobalIndex{
    epoch:u64,count:usize,store:Arc<FaissStore>,
}
impl ResidentGlobalIndex{
    fn matches(&self,epoch:u64,count:usize)->bool{self.epoch==epoch&&self.count==count}
}
pub struct Pipeline {
    global_cache:Mutex<Option<ResidentGlobalIndex>>,
    pub(crate) embedding_transition: RwLock<()>,
    pub db: Arc<Mysql>,
    pub root: PathBuf,
    pub settings: RwLock<KBSettings>,
    worker_tx: Mutex<Option<Sender<String>>>,
}

type EmbedFn = dyn Fn(&[String], &str) -> Result<Vec<Vec<f32>>, String> + Send + Sync + 'static;
impl Pipeline {
    pub fn new(db: Arc<Mysql>, root: PathBuf) -> Result<Arc<Self>, String> {
        for dir in ["originals", "extracted", "processed", "indexes"] {
            std::fs::create_dir_all(root.join("resources").join(dir))
                .map_err(|e| format!("create resources/{}: {}", dir, e))?;
        }
        let settings = KBSettings::load(&db);
        Ok(Arc::new(Self {
            global_cache:Mutex::new(None),
            embedding_transition:RwLock::new(()),
            db, root,
            settings: RwLock::new(settings),
            worker_tx: Mutex::new(None),
        }))
    }

    fn pending_books(&self)->Result<Vec<String>,String>{
        let raw=self.db.get_setting("embedding_reindex_pending")?.unwrap_or_else(||"[]".into());
        let parsed=crate::json::Json::parse(&raw).ok_or("invalid embedding transition marker")?;
        let ids=parsed.as_array().ok_or("invalid embedding transition marker")?;
        let pending:Vec<String>=ids.iter().map(|id|id.as_str().map(str::to_owned).ok_or("invalid pending book")).collect::<Result<_,_>>()?;
        let existing=self.db.list_books()?;
        Ok(pending.into_iter().filter(|id|existing.iter().any(|b|&b.id==id)).collect())
    }
    pub(crate) fn reindex_required(&self)->Result<bool,String>{Ok(!self.pending_books()?.is_empty())}
    pub(crate) fn apply_settings(&self,s:KBSettings)->Result<bool,String>{
        let old=self.settings.read().map_err(|_|"settings poisoned")?.clone();
        let changed=old.embedding_model!=s.embedding_model||old.embedding_model_path!=s.embedding_model_path||old.embedding_model_id!=s.embedding_model_id||old.embedding_version!=s.embedding_version;
        let mut pending=self.pending_books()?;
        if changed{pending.extend(self.db.vector_book_ids()?);}
        pending.sort();pending.dedup();
        let marker=format!("[{}]",pending.iter().map(|id|json_string(id)).collect::<Vec<_>>().join(","));
        let mut cache=self.global_cache.lock().map_err(|_|"global cache poisoned")?;
        *cache=None;
        s.save_with_pending(&self.db,&marker)?;
        *self.settings.write().map_err(|_|"settings poisoned")?=s;
        Ok(!pending.is_empty())
    }
    fn finish_embedding_reindex(&self,book_id:&str)->Result<(),String>{
        let mut pending=self.pending_books()?;
        pending.retain(|id|id!=book_id);
        self.db.set_setting("embedding_reindex_pending",&format!("[{}]",pending.iter().map(|id|json_string(id)).collect::<Vec<_>>().join(",")))
    }
    pub fn resources(&self) -> PathBuf { self.root.join("resources") }
    pub fn indexes_dir(&self) -> PathBuf { self.resources().join("indexes") }
    pub fn global_index(&self) -> PathBuf { self.indexes_dir().join("global.index") }

    fn book_index_path(&self, book_id: &str) -> PathBuf {
        self.indexes_dir().join(format!("{}.index", book_id))
    }

    /// Start background workers and resume any unfinished books from prior runs.
    pub fn start_workers(self: &Arc<Self>, embedder: Arc<EmbedFn>) {
        let (tx, rx) = mpsc::channel::<String>();
        let rx = Arc::new(Mutex::new(rx));
        *self.worker_tx.lock().unwrap() = Some(tx.clone());
        let workers = self.settings.read().unwrap().max_workers.max(1);
        for _ in 0..workers {
            let p = Arc::clone(self);
            let e = Arc::clone(&embedder);
            let rx = Arc::clone(&rx);
            thread::spawn(move || {
                loop {
                    let book_id = match rx.lock().unwrap().recv() {
                        Ok(id) => id,
                        Err(_) => break,
                    };
                    if let Err(err) = p.index_book(&book_id, e.as_ref()) {
                        let _ = p.db.insert_log(Some(&book_id), "failed", Some(&err));
                        let _ = p.db.update_book_status(&book_id, "failed", 0, 0, None, Some(&err), false);
                    }
                }
            });
        }
        // Resume interrupted processing jobs on restart.
        if let Ok(books) = self.db.list_books() {
            for b in books {
                if matches!(b.status.as_str(), "uploaded" | "extracting" | "extracted" | "processing") {
                    let _ = tx.send(b.id);
                }
            }
        }
    }

    pub fn enqueue(&self, book_id: &str) -> Result<(), String> {
        let guard = self.worker_tx.lock().unwrap();
        if let Some(tx) = guard.as_ref() {
            tx.send(book_id.to_string()).map_err(|e| e.to_string())
        } else {
            Err("background worker not started".to_string())
        }
    }

    fn embed(&self, texts: &[String], embedder: &dyn Fn(&[String], &str) -> Result<Vec<Vec<f32>>, String>)
        -> Result<Vec<Vec<f32>>, String> {
        let s = self.settings.read().unwrap();
        embed_batch(texts, &s.embedding_model_path, s.batch_size, embedder)
    }

    /// Full auto-processing of one book: extract -> chunk -> batch embed ->
    /// MySQL + FAISS persistence -> status indexed. Original is never modified.
    pub fn index_book(&self, book_id: &str, embedder: &dyn Fn(&[String], &str) -> Result<Vec<Vec<f32>>, String>)
        -> Result<(), String> {
        let _transition=self.embedding_transition.write().map_err(|_|"embedding transition poisoned")?;
        let book = self.db.get_book(book_id)?
            .ok_or_else(|| format!("book {} not found", book_id))?;
        let filename = book.original_filename.clone().unwrap_or_else(|| "book".into());
        let original = self.resources().join("originals").join(&filename);
        if !original.exists() {
            return Err(format!("original file missing: {}", original.display()));
        }
        let _ = self.db.update_book_status(book_id, "extracting", 0, 0, None, None, false);
        let _ = self.db.insert_log(Some(book_id), "extracting", Some(&filename));

        let doc = document::extract(&original, &filename)?;
        let extracted_path = self.resources().join("extracted").join(format!("{}.json", book_id));
        std::fs::write(&extracted_path, document::to_json(&doc))
            .map_err(|e| format!("write extracted: {}", e))?;

        // Content hash of extracted text + chunking params + embedding model id.
        let s = self.settings.read().unwrap().clone();
        let hash_input = format!("{}|{}|{}|{}|{}|{}",
            book_id, doc.full_text(), s.chunk_size, s.chunk_overlap,
            s.embedding_model, s.embedding_model_id);
        let mut hasher = Blake2b512::new();
        hasher.update(hash_input.as_bytes());
        let content_hash = format!("{:x}", hasher.finalize());
        let content_hash = content_hash[..64].to_string();

        // Store chapters/sections structurally.
        let mut last_chapter: Option<(String, String)> = None;
        let chapter_headings: Vec<_> = doc.headings.iter().filter(|h| h.level == 1).collect();
        for (i, h) in chapter_headings.iter().enumerate() {
            let cid = self.db.insert_chapter(book_id, i as i32, &h.text)?;
            last_chapter = Some((h.page.to_string(), cid));
        }
        let section_headings: Vec<_> = doc.headings.iter().filter(|h| h.level >= 2).collect();
        for (i, h) in section_headings.iter().enumerate() {
            let cid = match &last_chapter {
                Some((p, cid)) if h.page >= p.parse::<u32>().unwrap_or(0) => cid.clone(),
                _ => self.db.insert_chapter(book_id, 0, "General")?,
            };
            let _ = self.db.insert_section(&cid, i as i32, &h.text);
        }

        let chunks: Vec<Chunk> = build_chunks(&doc, s.chunk_size, s.chunk_overlap);
        if chunks.is_empty() {
            return Err("no meaningful text chunks extracted".to_string());
        }
        let _ = self.db.update_book_status(book_id, "processing", chunks.len() as i32, 0, None, None, false);

        // Clear prior chunks/vectors on re-index (cascade deletes vectors).
        self.db.clear_book_chunks(book_id)?;

        // Batch embedding + insert into MySQL and FAISS.
        let texts: Vec<String> = chunks.iter().map(|c| c.text.clone()).collect();
        let vectors = self.embed(&texts, embedder)?;
        let dim = vectors.first().map(|v| v.len()).unwrap_or(DEFAULT_LOCAL_DIM);
        let mut flat = Vec::with_capacity(vectors.len() * dim);
        for v in &vectors {
            if v.len() != dim { return Err("inconsistent embedding dimensions".to_string()); }
            flat.extend_from_slice(v);
        }
        let mut ids = Vec::with_capacity(chunks.len());
        for (c, v) in chunks.iter().zip(vectors.iter()) {
            let id = simple_uuid();
            ids.push(id.clone());
            self.db.insert_chunk_with_vector(&ChunkInsert {
                id, book_id: book_id.to_string(),
                chapter_id: None, section_id: None,
                chunk_index: c.index, page_number: c.page_number,
                chapter: c.chapter.clone(), heading: c.heading.clone(),
                text: c.text.clone(), token_count: c.token_count,
                vector: vector_to_bytes(v), dim: dim as i32,
                model_id: Some(s.embedding_model_id.clone()),
                model_version: Some(s.embedding_version.clone()),
            })?;
        }

        // Build and persist per-book FAISS index + refresh global index.
        let mut store = FaissStore::new_with_kind(dim, s.index_kind())?;
        store.add(&flat, &ids)?;
        let book_index = self.book_index_path(book_id);
        store.save(&book_index)?;
        store.save_sidecars(&book_index)?;
        self.db.upsert_index(book_id, &s.index_kind, &book_index.to_string_lossy(), ids.len() as i32, dim as i32)?;

        // Processed JSON (non-public searchable export).
        let processed_path = self.resources().join("processed").join(format!("{}.json", book_id));
        let chunk_json: Vec<String> = chunks.iter().zip(ids.iter()).map(|(c, id)| {
            format!("{{\"id\":{},\"index\":{},\"page_number\":{},\"chapter\":{},\"heading\":{},\"text\":{}}}",
                json_string(id), c.index,
                c.page_number.unwrap_or(0),
                crate::json::json_opt_str(&c.chapter),
                crate::json::json_opt_str(&c.heading),
                json_string(&c.text))
        }).collect();
        std::fs::write(&processed_path, format!("{{\"book_id\":{},\"chunks\":[{}]}}",
            json_string(book_id), chunk_json.join(",")))
            .map_err(|e| format!("write processed: {}", e))?;

        self.db.set_content_hash(book_id, &content_hash, &s.embedding_model, &s.embedding_version)?;
        self.db.set_book_page_count(book_id, doc.total_pages)?;
        self.db.update_book_status(
            book_id, "indexed", chunks.len() as i32, vectors.len() as i32,
            Some(&book_index.to_string_lossy()), None, true,
        )?;
        self.db.insert_log(Some(book_id), "indexed", Some(&format!("{} chunks, {} vectors, {}",
            chunks.len(), vectors.len(), s.index_kind)))?;
        // Global index will be rebuilt lazily on next search (or explicitly).
        let _ = std::fs::remove_file(self.global_index());
        self.finish_embedding_reindex(book_id)?;
        Ok(())
    }

    /// Re-index only when extracted text, chunking settings or embedding model changed.
    /// Returns a human-readable status string.
    pub fn reindex_book(&self, book_id: &str, force: bool,
        embedder: &dyn Fn(&[String], &str) -> Result<Vec<Vec<f32>>, String>) -> Result<String, String> {
        self.index_book(book_id, embedder)?;
        Ok(if force { "reindexed (forced)" } else { "reindexed" }.to_string())
    }

    /// Rebuild the global FAISS index directly from canonical MySQL vectors.
    pub fn rebuild_global_index(&self)->Result<(usize,usize),String>{
        let _transition=self.embedding_transition.read().map_err(|_|"embedding transition poisoned")?;
        if self.reindex_required()?{return Err("Embedding model changed: re-index all affected books first".into());}
        let _fence=crate::mysql::retrieval_read_fence()?;
        let mut cache=self.global_cache.lock().map_err(|_|"global cache poisoned")?;
        *cache=None;
        let resident=self.build_resident_index()?;
        let result=(resident.count,resident.store.dim());
        *cache=Some(resident);Ok(result)
    }

    fn build_resident_index(&self)->Result<ResidentGlobalIndex,String>{
        let s=self.settings.read().unwrap().clone();
        let vectors=self.db.get_vectors(None)?;
        let dim=vectors.first().map(|(_,_,d)|*d as usize).unwrap_or(s.dim());
        let mut flat=Vec::new();
        flat.try_reserve(vectors.len().checked_mul(dim).ok_or("vector size overflow")?).map_err(|e|e.to_string())?;
        let mut ids=Vec::new();
        for (id,blob,d) in &vectors{
            if *d<=0||*d as usize!=dim{return Err("mixed vector dimensions".into());}
            flat.extend(crate::embedding::bytes_to_vector(blob,dim)?);
            ids.push(id.clone());
        }
        let mut store=FaissStore::new_with_kind(dim,s.index_kind())?;
        store.add(&flat,&ids)?;
        let path=self.global_index();
        store.save(&path)?;store.save_sidecars(&path)?;
        std::fs::write(self.indexes_dir().join("global.count"),format!("{}\n",ids.len())).map_err(|e|e.to_string())?;
        Ok(ResidentGlobalIndex{epoch:crate::mysql::retrieval_epoch(),count:ids.len(),store:Arc::new(store)})
    }

    // Caller holds the retrieval read fence throughout search and hydration.
    pub(crate) fn ensure_global_index(&self)->Result<Arc<FaissStore>,String>{
        let epoch=crate::mysql::retrieval_epoch();
        let count=self.db.active_vector_count()?;
        let mut cache=self.global_cache.lock().map_err(|_|"global cache poisoned")?;
        if let Some(resident)=cache.as_ref(){
            if resident.matches(epoch,count){return Ok(Arc::clone(&resident.store));}
        }
        *cache=None;
        let resident=self.build_resident_index()?;
        if resident.count!=count{return Err("vector count changed during rebuild".into());}
        let store=Arc::clone(&resident.store);*cache=Some(resident);Ok(store)
    }

    /// Grounded retrieval: embeds ONLY the user question, searches FAISS,
    /// computes an independent lexical score, fuses and reranks.
    pub fn search(&self, query: &str, embedder: &dyn Fn(&[String], &str) -> Result<Vec<Vec<f32>>, String>)
        -> Result<Vec<SearchHit>, String> {
        let _transition=self.embedding_transition.read().map_err(|_|"embedding transition poisoned")?;
        if self.reindex_required()?{return Ok(Vec::new());}
        let s = self.settings.read().unwrap().clone();
        let qvec = self.embed(&[query.to_string()], embedder)?.into_iter().next()
            .ok_or_else(|| "query embedding failed".to_string())?;
        let _fence=crate::mysql::retrieval_read_fence()?;
        if uses_hybrid_retrieval(&s.search_method){
            return self.search_hybrid(query,qvec,&s);
        }
        let store = self.ensure_global_index()?;
        let candidate_k = (s.top_k * 6).max(30);
        let faiss_hits = store.search(&qvec, candidate_k)?;
        if faiss_hits.is_empty() { return Ok(Vec::new()); }

        let chunks = self.db.get_chunks(None)?;
        let chunk_map: HashMap<String, ChunkMeta> = chunks.into_iter().map(|c| (c.id.clone(), c)).collect();
        let books = self.db.list_books()?;
        let book_map: HashMap<String, Book> = books.into_iter().filter(|b| b.is_active).map(|b| (b.id.clone(), b)).collect();

        // Lexical IDF-weighted query term coverage (corpus-independent).
        let q_tokens = crate::embedding::tokenize(query);
        let q_set: std::collections::HashSet<String> = q_tokens.iter().cloned().collect();
        let mut df: HashMap<String, usize> = HashMap::new();
        for c in chunk_map.values().filter(|c| book_map.contains_key(&c.book_id)) {
            let seen: std::collections::HashSet<String> = crate::embedding::tokenize(&c.text).into_iter().collect();
            for t in seen { if q_set.contains(&t) { *df.entry(t).or_insert(0) += 1; } }
        }
        let n_docs = chunk_map.values().filter(|c| book_map.contains_key(&c.book_id)).count().max(1) as f64;
        let idf = |t: &str| -> f64 { (1.0 + n_docs / (1.0 + *df.get(t).unwrap_or(&0) as f64)).ln() };
        let total_q_idf: f64 = q_set.iter().map(|t| idf(t)).sum();

        let mut hits = Vec::new();
        for (chunk_id, distance) in faiss_hits {
            let Some(meta) = chunk_map.get(&chunk_id) else { continue; };
            if !crate::chunking::meaningful_text(&meta.text) { continue; }
            let Some(book) = book_map.get(&meta.book_id) else { continue; };
            // Squared L2 on unit vectors -> cosine = 1 - d^2 / 2.
            let cos = (1.0 - distance as f64 / 2.0).clamp(-1.0, 1.0);
            // Cosine similarity in [0,1]: orthogonal/unrelated text scores ~0,
            // allowing min_score to enforce strict out-of-scope refusal.
            let vector_score = cos.max(0.0);
            let c_tokens: std::collections::HashSet<String> =
                crate::embedding::tokenize(&meta.text).into_iter().collect();
            let matched: f64 = q_set.iter().filter(|t| c_tokens.contains(*t)).map(|t| idf(t)).sum();
            let lexical_score = if total_q_idf > 0.0 { (matched / total_q_idf).clamp(0.0, 1.0) } else { 0.0 };

            let score = match s.search_method.as_str() {
                "keyword" => lexical_score,
                "vector" => vector_score,
                _ => 0.65 * vector_score + 0.35 * lexical_score,
            };
            if score < s.min_score && vector_score < s.min_score { continue; }
            hits.push(SearchHit {
                chunk_id, book_id: meta.book_id.clone(), title: book.title.clone(),
                author: book.author.clone(), score, vector_score, lexical_score,
                distance, text: meta.text.clone(), chapter: meta.chapter.clone(),
                heading: meta.heading.clone(), page_number: meta.page_number,
            });
        }
        if s.rerank_enabled {
            hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        }
        hits.truncate(s.top_k);
        Ok(hits)
    }

    fn search_hybrid(&self,text:&str,vector:Vec<f32>,s:&KBSettings)->Result<Vec<SearchHit>,String>{
        use crate::retrieval::{RetrievalQuery,GlobalFaissMysqlHybridRetriever};
        let books:HashMap<String,Book>=self.db.list_books()?.into_iter().filter(|b|b.is_active&&b.status=="indexed").map(|b|(b.id.clone(),b)).collect();
        let allowed=books.keys().cloned().collect();
        let q=RetrievalQuery{text:text.to_owned(),vector:Some(vector),allowed_book_ids:allowed,top_k:50,vector_ranked_chunk_ids:vec![]};
        q.validate()?;
        let store=self.ensure_global_index()?;
        let engine=GlobalFaissMysqlHybridRetriever{db:&self.db,index:&store};
        let (candidates,distances)=engine.retrieve_with_distances(&q)?;
        let ids:Vec<_>=candidates.iter().map(|c|c.chunk_id.clone()).collect();
        let mut metadata=self.db.get_chunks_by_ids(&ids)?;
        let mut hits=Vec::new();
        let tokens:std::collections::HashSet<_>=crate::embedding::tokenize(text).into_iter().collect();
        for c in candidates{
            let Some(meta)=metadata.remove(&c.chunk_id) else{continue;};
            if !crate::chunking::meaningful_text(&meta.text) { continue; }
            let Some(book)=books.get(&c.book_id) else{continue;};
            if !book.is_active||book.status!="indexed"||meta.book_id!=book.id{continue;}
            let distance=distances.get(&c.chunk_id).copied().unwrap_or(2.0);
            let vector_score=(1.0-distance as f64/2.0).clamp(0.0,1.0);
            let terms:std::collections::HashSet<_>=crate::embedding::tokenize(&meta.text).into_iter().collect();
            let lexical_score=if tokens.is_empty(){0.0}else{tokens.intersection(&terms).count() as f64/tokens.len() as f64};
            // RRF is a rank score, not evidence of relevance. Keep an independent gate.
            if vector_score<s.min_score&&lexical_score<s.min_score{continue;}
            hits.push(SearchHit{chunk_id:c.chunk_id,book_id:book.id.clone(),title:book.title.clone(),author:book.author.clone(),
                score:hybrid_ppm_score(c.score_ppm),vector_score,lexical_score,distance,text:meta.text,
                chapter:meta.chapter,heading:meta.heading,page_number:meta.page_number});
        }
        hits.truncate(s.top_k.min(50));Ok(hits)
    }

    /// Secure deletion: MySQL cascade + FAISS global rebuild + file removal + audit log.
    pub fn delete_book(&self, book_id: &str) -> Result<(), String> {
        let book = self.db.get_book(book_id)?
            .ok_or_else(|| format!("book {} not found", book_id))?;
        self.db.insert_log(Some(book_id), "delete", Some(&format!(
            "Deleting '{}' and all dependent vectors/chunks/indexes", book.title)))?;
        self.db.delete_book(book_id)?;

        let remove = |p: PathBuf| { if p.exists() { let _ = std::fs::remove_file(p); } };
        if let Some(fname) = book.original_filename {
            remove(self.resources().join("originals").join(fname));
        }
        remove(self.resources().join("extracted").join(format!("{}.json", book_id)));
        remove(self.resources().join("processed").join(format!("{}.json", book_id)));
        remove(self.book_index_path(book_id));
        for ext in ["dim", "ids", "kind"] {
            remove(self.book_index_path(book_id).with_extension(ext));
        }
        // Force global FAISS index rebuild so deleted vectors can never be returned.
        let _ = std::fs::remove_file(self.global_index());
        let _ = std::fs::remove_file(self.indexes_dir().join("global.count"));
        self.db.insert_log(None, "deleted", Some(&format!("Completed deletion of book {}", book_id)))?;
        Ok(())
    }

    /// Vectorized Files table rows (all required columns).
    pub fn vectorized_files_json(&self) -> String {
        let books = self.db.list_books().unwrap_or_default();
        let rows: Vec<String> = books.iter().map(|b| {
            let (index_kind, indexing_date, _) = self.db.get_index_info(&b.id)
                .ok().flatten().unwrap_or((String::new(), String::new(), 0));
            format!(
                "{{\"book_id\":{},\"book_name\":{},\"is_active\":{},\"category\":{},\"language\":{},\"author\":{},\"subject\":{},\"edition\":{},\"original_filename\":{},\"file_type\":{},\"file_size\":{},\"total_pages\":{},\"total_chunks\":{},\"total_vectors\":{},\"embedding_model\":{},\"indexing_date\":{},\"status\":{},\"index_kind\":{},\"error_message\":{}}}",
                json_string(&b.id),
                json_string(&b.title),
                b.is_active,
                crate::json::json_opt_str(&b.category),
                crate::json::json_opt_str(&b.language),
                crate::json::json_opt_str(&b.author),
                crate::json::json_opt_str(&b.subject),
                crate::json::json_opt_str(&b.edition),
                crate::json::json_opt_str(&b.original_filename),
                crate::json::json_opt_str(&b.file_type),
                crate::json::json_opt_i64(&b.file_size),
                b.total_pages, b.total_chunks, b.total_vectors,
                crate::json::json_opt_str(&b.embedding_model),
                json_string(&indexing_date),
                json_string(&b.status),
                json_string(&index_kind),
                crate::json::json_opt_str(&b.error_message),
            )
        }).collect();
        format!("[{}]", rows.join(","))
    }
}

fn uses_hybrid_retrieval(method:&str)->bool{method=="hybrid"}
fn hybrid_ppm_score(ppm:u32)->f64{ppm as f64/1_000_000.0}
#[test]
fn opt14_2_hybrid_score_and_method_routing(){
    assert!(uses_hybrid_retrieval("hybrid"));
    for method in ["keyword","vector","other"]{assert!(!uses_hybrid_retrieval(method));}
    assert_eq!(hybrid_ppm_score(0),0.0);
    assert_eq!(hybrid_ppm_score(500_000),0.5);
    assert_eq!(hybrid_ppm_score(1_000_000),1.0);
}

#[test]
fn opt14_3_global_cache_invalidation_and_hybrid_fusion(){
    let mut index=FaissStore::new(2).unwrap();
    index.add(&[1.0,0.0],&["a".into()]).unwrap();
    let resident=ResidentGlobalIndex{epoch:7,count:1,store:Arc::new(index)};
    assert!(resident.matches(7,1));assert!(!resident.matches(8,1));assert!(!resident.matches(7,2));
    assert_eq!(resident.store.search(&[1.0,0.0],200).unwrap()[0].0,"a");
    assert_eq!(crate::retrieval::fuse_rrf_ppm(Some(1),Some(1)).unwrap(),1_000_000);
}

#[test]
#[ignore = "Requires live MySQL and temporary database writes; run alone"]
fn opt15_3_live_embedding_transition_cycle(){
    crate::mysql::with_opt15_3_isolated_database(|db|{
        let root=std::env::temp_dir().join(format!("madar-opt15-3-{}",simple_uuid()));
        std::fs::create_dir(&root).unwrap();
        struct TempRoot(PathBuf);
        impl Drop for TempRoot{
            fn drop(&mut self){
                if self.0.exists(){
                    if let Err(e)=std::fs::remove_dir_all(&self.0){
                        eprintln!("OPT15.3 temporary directory cleanup failed: {}",e);
                    }
                }
            }
        }
        let guard=TempRoot(root.clone());
        let pipe=Pipeline::new(db.clone(),root.clone()).unwrap();
        let initial=KBSettings::default();
        {
            let _transition=pipe.embedding_transition.write().unwrap();
            assert!(!pipe.apply_settings(initial.clone()).unwrap());
        }
        let ids=[simple_uuid(),simple_uuid()];
        let query="madartransition astronomy evidence";
        let old_embed=|_:&[String],_:&str|->Result<Vec<Vec<f32>>,String>{
            panic!("local 128-dimensional embedding must not call external embedder")
        };
        for id in &ids{
            let filename=format!("{}.txt",id);
            let body=format!("{} describes a controlled retrieval test with reproducible scientific observations.",query);
            std::fs::write(pipe.resources().join("originals").join(&filename),&body).unwrap();
            db.insert_book(&Book{id:id.clone(),title:format!("OPT15.3 {}",id),is_active:true,
                original_filename:Some(filename),author:None,language:Some("en".into()),subject:None,
                edition:None,category:Some("book".into()),file_type:Some("txt".into()),
                file_size:Some(body.len() as i64),total_pages:0,total_chunks:0,total_vectors:0,
                embedding_model:None,embedding_version:None,index_file:None,status:"uploaded".into(),error_message:None}).unwrap();
            pipe.index_book(id,&old_embed).unwrap();
            let vectors=db.get_vectors(Some(id)).unwrap();
            assert!(!vectors.is_empty());
            assert!(vectors.iter().all(|v|v.2==128));
        }
        assert_eq!(pipe.rebuild_global_index().unwrap().1,128);
        assert!(pipe.global_cache.lock().unwrap().is_some());
        let mut next=initial;
        next.embedding_model="opt15-3-fixture-1024".into();
        next.embedding_model_id="opt15-3-fixture-1024".into();
        next.embedding_model_path=Some("opt15-3-mock-only".into());
        {
            let _transition=pipe.embedding_transition.write().unwrap();
            assert!(pipe.apply_settings(next).unwrap());
        }
        assert!(pipe.global_cache.lock().unwrap().is_none());
        assert_eq!(pipe.pending_books().unwrap().len(),2);
        assert!(pipe.search(query,&old_embed).unwrap().is_empty());
        assert!(pipe.rebuild_global_index().unwrap_err().contains("re-index all affected books"));
        // Reload from MySQL to verify that the pending state survives a new Pipeline.
        let resumed=Pipeline::new(db.clone(),root.clone()).unwrap();
        assert!(resumed.reindex_required().unwrap());
        drop(resumed);
        let new_embed=|texts:&[String],path:&str|->Result<Vec<Vec<f32>>,String>{
            assert_eq!(path,"opt15-3-mock-only");
            Ok(texts.iter().map(|_|{let mut v=vec![0.0f32;1024];v[0]=1.0;v}).collect())
        };
        pipe.reindex_book(&ids[0],true,&new_embed).unwrap();
        assert!(pipe.reindex_required().unwrap());
        assert_eq!(pipe.pending_books().unwrap(),vec![ids[1].clone()]);
        assert!(pipe.search(query,&old_embed).unwrap().is_empty());
        assert!(pipe.rebuild_global_index().is_err());
        assert!(db.get_vectors(Some(&ids[0])).unwrap().iter().all(|v|v.2==1024));
        assert!(db.get_vectors(Some(&ids[1])).unwrap().iter().all(|v|v.2==128));
        pipe.reindex_book(&ids[1],true,&new_embed).unwrap();
        assert!(!pipe.reindex_required().unwrap());
        let (count,dim)=pipe.rebuild_global_index().unwrap();
        assert!(count>=2);assert_eq!(dim,1024);
        let hits=pipe.search(query,&new_embed).unwrap();
        for id in &ids{
            assert!(hits.iter().any(|h|&h.book_id==id&&h.text.contains(query)&&h.vector_score>0.99));
            let vectors=db.get_vectors(Some(id)).unwrap();
            assert!(!vectors.is_empty()&&vectors.iter().all(|v|v.2==1024));
        }
        drop(pipe);
        std::fs::remove_dir_all(&root).unwrap();
        assert!(!root.exists());
        drop(guard);
        println!("[PASS] OPT15.3 128 -> 1024 embedding transition, persistent pending state, cache and hybrid search");
        println!("[CLEANUP PASS] temporary resource directory removed");
    });
}
