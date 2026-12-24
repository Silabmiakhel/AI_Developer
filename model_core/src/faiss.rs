//! FAISS vector store backed by the vendored FAISS C API + real OpenBLAS.
//!
//! Rust-only vectorization/search layer for MADAR. Supports exact `IndexFlatL2`
//! and approximate `IndexHNSWFlat` (via `faiss_index_factory("HNSW<M>,Flat")`).
//! Persists FAISS index + id mapping + metadata under `resources/indexes/<id>.*`.

use std::ffi::{c_char, c_int, CStr, CString};
use std::os::raw::c_void;
use std::path::{Path, PathBuf};
use std::ptr;

// Importing faiss-sys bindings keeps the dependency from being pruned as unused,
// propagating its native link directives (static faiss_c/faiss + real OpenBLAS).
#[allow(unused_imports)]
use faiss_sys::*;

/// FAISS `idx_t` is `int64_t` by default.
type Idx = i64;

extern "C" {
    fn faiss_IndexFlatL2_new_with(p_index: *mut *mut c_void, d: Idx) -> c_int;
    fn faiss_index_factory(
        p_index: *mut *mut c_void,
        d: c_int,
        description: *const c_char,
        metric: u32,
    ) -> c_int;
    fn faiss_Index_add(index: *mut c_void, n: Idx, x: *const f32) -> c_int;
    fn faiss_Index_search(
        index: *mut c_void,
        n: Idx,
        x: *const f32,
        k: Idx,
        distances: *mut f32,
        labels: *mut Idx,
    ) -> c_int;
    fn faiss_Index_d(index: *const c_void) -> c_int;
    fn faiss_Index_ntotal(index: *mut c_void) -> Idx;
    fn faiss_Index_free(index: *mut c_void);
    fn faiss_get_last_error() -> *const c_char;
    fn faiss_write_index_fname(index: *const c_void, f: *const c_char) -> c_int;
    fn faiss_read_index_fname(fname: *const c_char, io_flags: c_int, p_out: *mut *mut c_void) -> c_int;
}

/// Supported FAISS index types.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexKind {
    /// Exact brute-force squared L2 search.
    FlatL2,
    /// Hierarchical Navigable Small World graph over Flat storage (approximate L2),
    /// `m` = number of bi-directional links per node (typically 16 or 32).
    HnswFlat { m: usize },
}

impl IndexKind {
    pub fn as_str(&self) -> String {
        match self {
            IndexKind::FlatL2 => "IndexFlatL2".to_string(),
            IndexKind::HnswFlat { m } => format!("IndexHNSWFlat(M={})", m),
        }
    }

    pub fn factory_string(&self) -> String {
        match self {
            IndexKind::FlatL2 => "Flat".to_string(),
            IndexKind::HnswFlat { m } => format!("HNSW{},Flat", m),
        }
    }

    pub fn parse(s: &str) -> Self {
        let s = s.trim();
        if let Some(rest) = s.strip_prefix("HNSW") {
            let m = rest.split(',').next().and_then(|v| v.parse::<usize>().ok()).unwrap_or(16);
            return IndexKind::HnswFlat { m };
        }
        IndexKind::FlatL2
    }
}

fn faiss_check(rc: c_int, op: &str) -> Result<(), String> {
    if rc == 0 {
        return Ok(());
    }
    let err_ptr = unsafe { faiss_get_last_error() };
    let msg = if err_ptr.is_null() {
        "unknown faiss error".to_string()
    } else {
        // FAISS owns this error buffer; borrow and copy it without freeing it.
        unsafe { CStr::from_ptr(err_ptr) }
            .to_string_lossy()
            .into_owned()
    };
    Err(format!("faiss {} failed (code {}): {}", op, rc, msg))
}

/// FAISS vector index with a row -> external-id mapping.
pub struct FaissStore {
    ptr: *mut c_void,
    dim: usize,
    kind: IndexKind,
    ids: Vec<String>,
}

// SAFETY: uniquely owned CPU index; mutation requires &mut self; Drop runs once.
// Shared operations are read-only CPU searches/serialization. No GPU indexes.
// Native CPU search concurrency contract: FAISS Threads-and-asynchronous-calls.
unsafe impl Send for FaissStore {}
unsafe impl Sync for FaissStore {}

impl FaissStore {
    pub fn new(dim: usize) -> Result<Self, String> {
        Self::new_with_kind(dim, IndexKind::FlatL2)
    }

    pub fn new_with_kind(dim: usize, kind: IndexKind) -> Result<Self, String> {
        if dim == 0 || dim > c_int::MAX as usize { return Err("Invalid FAISS dimension".into()); }
        let mut ptr: *mut c_void = ptr::null_mut();
        match kind {
            IndexKind::FlatL2 => {
                faiss_check(
                    unsafe { faiss_IndexFlatL2_new_with(&mut ptr, dim as Idx) },
                    "IndexFlatL2_new_with",
                )?;
            }
            IndexKind::HnswFlat { .. } => {
                let desc = CString::new(kind.factory_string()).map_err(|e| e.to_string())?;
                faiss_check(
                    unsafe { faiss_index_factory(&mut ptr, dim as c_int, desc.as_ptr(), 1) },
                    "index_factory(HNSW)",
                )?;
            }
        }
        if ptr.is_null() {
            return Err("faiss returned null index pointer".to_string());
        }
        Ok(Self { ptr, dim, kind, ids: Vec::new() })
    }

    pub fn dim(&self) -> usize { self.dim }
    pub fn kind(&self) -> IndexKind { self.kind }
    pub fn len(&self) -> Idx { unsafe { faiss_Index_ntotal(self.ptr) } }
    pub fn is_empty(&self) -> bool { self.len() == 0 }

    /// Add `vectors` (f32, row-major, `n*dim`) with matching external ids.
    pub fn add(&mut self, vectors: &[f32], ids: &[String]) -> Result<(), String> {
        let n = ids.len();
        if n.checked_mul(self.dim) != Some(vectors.len()) || vectors.iter().any(|v| !v.is_finite()) {
            return Err(format!(
                "vector length {} does not match n={} x dim={}",
                vectors.len(), n, self.dim
            ));
        }
        if n == 0 { return Ok(()); }
        if n > Idx::MAX as usize { return Err("Too many vectors".into()); }
        self.ids.try_reserve(n).map_err(|e| e.to_string())?;
        let owned_ids = ids.to_vec();
        faiss_check(unsafe { faiss_Index_add(self.ptr, n as Idx, vectors.as_ptr()) }, "Index_add")?;
        self.ids.extend(owned_ids);
        Ok(())
    }

    /// Search `query` (length `dim`) for `k` nearest vectors by squared L2.
    /// Returns `Vec<(external_id, squared_l2_distance)>` sorted ascending.
    pub fn search(&self, query: &[f32], k: usize) -> Result<Vec<(String, f32)>, String> {
        if query.len() != self.dim || query.iter().any(|v| !v.is_finite()) {
            return Err(format!("query length {} does not match dim {}", query.len(), self.dim));
        }
        let ntotal = usize::try_from(self.len()).map_err(|_| "Invalid native count")?;
        if ntotal != self.ids.len() { return Err("Native count mismatch".into()); }
        if ntotal == 0 || k == 0 { return Ok(Vec::new()); }
        let k = k.min(ntotal);
        let mut distances = vec![0.0f32; k];
        let mut labels = vec![0i64; k];
        faiss_check(
            unsafe {
                faiss_Index_search(
                    self.ptr, 1, query.as_ptr(), k as Idx,
                    distances.as_mut_ptr(), labels.as_mut_ptr(),
                )
            },
            "Index_search",
        )?;
        let mut out = Vec::with_capacity(k);
        for i in 0..k {
            let label = labels[i];
            if label < 0 { continue; }
            let id = self.ids.get(label as usize).cloned().ok_or("FAISS label missing from ID mapping")?;
            if !distances[i].is_finite() { return Err("Non-finite native distance".into()); }
            out.push((id, distances[i]));
        }
        Ok(out)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let cpath = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        faiss_check(unsafe { faiss_write_index_fname(self.ptr, cpath.as_ptr()) }, "write_index_fname")
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let cpath = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
        let mut ptr: *mut c_void = ptr::null_mut();
        let rc = unsafe { faiss_read_index_fname(cpath.as_ptr(), 0, &mut ptr) };
        faiss_check(rc, "read_index_fname")?;
        if ptr.is_null() {
            return Err("faiss read_index_fname returned null index".to_string());
        }
        let dim = read_sidecar(path, "dim")
            .and_then(|s| s.trim().parse::<usize>().ok())
            .unwrap_or(0);
        let kind = read_sidecar(path, "kind")
            .map(|s| IndexKind::parse(&s))
            .unwrap_or(IndexKind::FlatL2);
        if dim == 0 {
            unsafe { faiss_Index_free(ptr); }
            return Err(format!("dimension sidecar not found for {}", path.display()));
        }
        let ids: Vec<String> = read_sidecar(path, "ids")
            .unwrap_or_default()
            .lines().filter(|l| !l.is_empty()).map(|s| s.to_string()).collect();
        if unsafe { faiss_Index_d(ptr) } as usize != dim || unsafe { faiss_Index_ntotal(ptr) } != ids.len() as i64 {
            unsafe { faiss_Index_free(ptr); }
            return Err("FAISS native dimension or ID count mismatch".into());
        }
        Ok(Self { ptr, dim, kind, ids })
    }

    pub fn save_sidecars(&self, path: &Path) -> Result<(), String> {
        write_sidecar(path, "dim", &format!("{}\n", self.dim))?;
        write_sidecar(path, "kind", &format!("{}\n", self.kind.as_str()))?;
        let ids_text = self.ids.iter().map(|s| format!("{}\n", s)).collect::<String>();
        write_sidecar(path, "ids", &ids_text)
    }
}

fn sidecar_path(path: &Path, ext: &str) -> PathBuf {
    path.with_extension(ext)
}

fn read_sidecar(path: &Path, ext: &str) -> Option<String> {
    let p = sidecar_path(path, ext);
    if p.exists() { std::fs::read_to_string(p).ok() } else { None }
}

fn write_sidecar(path: &Path, ext: &str, content: &str) -> Result<(), String> {
    std::fs::write(sidecar_path(path, ext), content).map_err(|e| e.to_string())
}

impl Drop for FaissStore {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { faiss_Index_free(self.ptr); }
        }
    }
}

/// Default directory for persisted FAISS indexes.
pub fn indexes_dir(project_root: &Path) -> PathBuf {
    project_root.join("resources").join("indexes")
}

/// Independent pure-Rust brute-force squared-L2 reference (no FAISS).
/// Used to validate FAISS search correctness and measure HNSW recall.
pub fn reference_exact_l2(
    corpus: &[f32],
    dim: usize,
    query: &[f32],
    k: usize,
) -> Vec<(usize, f32)> {
    let n = corpus.len() / dim;
    let mut scored: Vec<(usize, f32)> = (0..n)
        .map(|i| {
            let mut sum = 0.0f32;
            for d in 0..dim {
                let diff = corpus[i * dim + d] - query[d];
                sum += diff * diff;
            }
            (i, sum)
        })
        .collect();
    scored.sort_by(|a, b| a.1.total_cmp(&b.1));
    scored.truncate(k);
    scored
}

/// Deterministic LCG pseudo-random generator for reproducible benchmarks/tests.
pub fn deterministic_vectors(n: usize, dim: usize, seed: u64) -> Vec<f32> {
    let mut state = seed;
    let mut out = Vec::with_capacity(n * dim);
    for i in 0..n {
        // 32 cluster centroids so approximate search has structure to exploit.
        let cluster = (i % 32) as f32;
        for d in 0..dim {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let r = ((state >> 33) as f32) / ((1u64 << 31) as f32); // [0,1)
            let centroid = ((cluster * 7.13 + d as f32 * 0.37).sin()) * 2.0;
            out.push(centroid + (r - 0.5) * 0.8);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() <= 1e-3 * (1.0 + a.abs().max(b.abs()))
    }

    #[test]
    fn repeated_native_errors_do_not_take_ownership() {
        let mut store = FaissStore::new(2).expect("create index");
        let missing = std::env::temp_dir().join(format!(
            "madar_missing_faiss_{}_{}", std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        )).join("missing.index");
        for _ in 0..3 {
            assert!(FaissStore::load(&missing).is_err());
        }
        store.add(&[1.0, 2.0], &["a".into()]).unwrap();
        assert!(store.search(&[1.0, 2.0], 0).unwrap().is_empty());
        assert_eq!(store.search(&[1.0, 2.0], 1).unwrap()[0].0, "a");
    }

    #[test]
    fn flat_l2_add_and_search() {
        let dim = 4;
        let mut store = FaissStore::new(dim).expect("create index");
        let vectors: Vec<f32> = vec![
            1.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0, 0.0,
            0.0, 0.0, 1.0, 0.0,
            1.0, 1.0, 0.0, 0.0,
        ];
        let ids = vec!["a".into(), "b".into(), "c".into(), "d".into()];
        store.add(&vectors, &ids).expect("add vectors");
        assert_eq!(store.len(), 4);
        let results = store.search(&[1.0, 0.0, 0.0, 0.0], 2).expect("search");
        assert_eq!(results[0].0, "a");
        assert!(approx_eq(results[0].1, 0.0));
        let results = store.search(&[0.0, 1.0, 0.0, 0.0], 1).expect("search");
        assert_eq!(results[0].0, "b");
    }

    #[test]
    fn flat_l2_matches_independent_reference() {
        // Item 3: compare FAISS results against pure-Rust exact L2 computation.
        let dim = 32;
        let n = 500;
        let corpus = deterministic_vectors(n, dim, 0x5EED);
        let ids: Vec<String> = (0..n).map(|i| format!("chunk-{}", i)).collect();
        let mut store = FaissStore::new(dim).expect("create FlatL2");
        store.add(&corpus, &ids).expect("add vectors");

        for q in 0..20 {
            let query = deterministic_vectors(1, dim, 0xBEEF + q as u64);
            let expected = reference_exact_l2(&corpus, dim, &query, 10);
            let actual = store.search(&query, 10).expect("FAISS search");
            assert_eq!(actual.len(), expected.len());
            for (i, ((exp_id, exp_dist), (act_id, act_dist))) in
                expected.iter().zip(actual.iter()).enumerate()
            {
                assert_eq!(act_id, &ids[*exp_id], "top-{} id mismatch for query {}", i, q);
                assert!(
                    approx_eq(*act_dist, *exp_dist),
                    "top-{} distance mismatch: faiss={} reference={}",
                    i, act_dist, exp_dist
                );
            }
        }
    }

    #[test]
    fn hnsw_matches_reference_for_small_corpus() {
        let dim = 16;
        let n = 1000;
        let corpus = deterministic_vectors(n, dim, 0xC0FFEE);
        let ids: Vec<String> = (0..n).map(|i| format!("h-{}", i)).collect();
        let mut store = FaissStore::new_with_kind(dim, IndexKind::HnswFlat { m: 16 })
            .expect("create HNSWFlat");
        store.add(&corpus, &ids).expect("add HNSW vectors");

        let mut total_hits = 0;
        let queries = 20;
        for q in 0..queries {
            let query = deterministic_vectors(1, dim, 0x1234 + q as u64);
            let expected = reference_exact_l2(&corpus, dim, &query, 5);
            let actual = store.search(&query, 5).expect("HNSW search");
            let exp_ids: Vec<String> = expected.iter().map(|(i, _)| ids[*i].clone()).collect();
            total_hits += actual.iter().filter(|(id, _)| exp_ids.contains(id)).count();
        }
        let recall = total_hits as f64 / (queries * 5) as f64;
        assert!(recall >= 0.90, "HNSW recall@5 too low: {:.3}", recall);
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dim = 3;
        let mut store = FaissStore::new(dim).expect("create index");
        let vectors: Vec<f32> = vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let ids = vec!["x".into(), "y".into()];
        store.add(&vectors, &ids).expect("add vectors");

        let tmp = std::env::temp_dir().join(format!("madar_faiss_test_{}.index", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        store.save(&tmp).expect("save index");
        store.save_sidecars(&tmp).expect("save sidecars");

        let loaded = FaissStore::load(&tmp).expect("load index");
        assert_eq!(loaded.dim, dim);
        assert_eq!(loaded.kind(), IndexKind::FlatL2);
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded.ids, ids);

        let results = loaded.search(&[4.0, 5.0, 6.0], 1).expect("search");
        assert_eq!(results[0].0, "y");

        for ext in ["", "dim", "ids", "kind"] {
            let p = if ext.is_empty() { tmp.clone() } else { tmp.with_extension(ext) };
            let _ = std::fs::remove_file(p);
        }
    }
}

#[cfg(test)]
mod safety_regression {
    use super::*;
    #[test]
    fn invalid_inputs_preserve_index() {
        assert!(FaissStore::new(0).is_err());
        let mut f=FaissStore::new(2).unwrap();
        assert!(f.add(&[f32::NAN,0.], &["bad".into()]).is_err());
        assert!(f.add(&[1.], &["bad".into()]).is_err());
        assert_eq!(f.len(),0);
        f.add(&[1.,0.], &["good".into()]).unwrap();
        assert!(f.search(&[f32::INFINITY,0.],1).is_err());
        assert_eq!(f.search(&[1.,0.],1).unwrap()[0].0,"good");
    }
    #[test]
    fn concurrent_cpu_readers() {
        let mut f=FaissStore::new(2).unwrap();
        f.add(&[1.,0.,0.,1.], &["a".into(),"b".into()]).unwrap();
        let f=std::sync::Arc::new(f);
        let barrier=std::sync::Arc::new(std::sync::Barrier::new(4));
        let threads:Vec<_>=(0..4).map(|_| {
            let f=f.clone(); let b=barrier.clone();
            std::thread::spawn(move || { b.wait(); for _ in 0..250 {
                assert_eq!(f.search(&[1.,0.],1).unwrap()[0].0,"a");
                assert_eq!(f.search(&[0.,1.],1).unwrap()[0].0,"b");
            } })
        }).collect();
        for t in threads {t.join().unwrap();}
    }
}
