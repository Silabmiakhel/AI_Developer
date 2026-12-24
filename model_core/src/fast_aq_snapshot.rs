use crate::faiss::FaissStore;
use blake2::{Blake2b512, Digest};
use std::{fs, io::Read, path::{Path, PathBuf}};

fn root() -> PathBuf {
    std::env::var_os("MADAR_FAST_AQ_SNAPSHOT_DIR").map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("resources/indexes/fast_aq"))
}
pub fn fingerprint(model: &str, questions: &[String]) -> String {
    let mut h = Blake2b512::new();
    h.update(b"fast-aq-flat-l2-v1");
    h.update((model.len() as u64).to_le_bytes()); h.update(model.as_bytes());
    for q in questions { h.update((q.len() as u64).to_le_bytes()); h.update(q.as_bytes()); }
    format!("{:x}", h.finalize())
}
fn digest(path: &Path) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let mut h = Blake2b512::new();
    let mut buf = [0u8; 65536];
    loop { let n = f.read(&mut buf).ok()?; if n == 0 { break; } h.update(&buf[..n]); }
    Some(format!("{:x}", h.finalize()))
}
fn files(dir: &Path) -> [PathBuf;4] {
    ["data.index","data.dim","data.kind","data.ids"].map(|n| dir.join(n))
}
pub fn load(key: &str, questions: &[String]) -> Option<FaissStore> {
    load_from(&root(), key, questions)
}
pub fn load_from(root: &Path, key: &str, questions: &[String]) -> Option<FaissStore> {
    let dir = root.join(key);
    let manifest = fs::read_to_string(dir.join("checksums")).ok()?;
    let actual = files(&dir).iter().map(|p| digest(p)).collect::<Option<Vec<_>>>()?.join("\n");
    if manifest != actual { return None; }
    let ids = fs::read_to_string(dir.join("data.ids")).ok()?;
    if !ids.lines().eq(questions.iter().map(String::as_str)) { return None; }
    let dim: usize = fs::read_to_string(dir.join("data.dim")).ok()?.trim().parse().ok()?;
    if dim == 0 || dim > 8192 { return None; }
    if fs::read_to_string(dir.join("data.kind")).ok()?.trim() != "IndexFlatL2" { return None; }
    let index = FaissStore::load(&dir.join("data.index")).ok()?;
    if index.len() != questions.len() as i64 || index.dim() != dim { return None; }
    Some(index)
}
pub fn save(key: &str, index: &FaissStore) -> Result<(), String> {
    save_to(&root(), key, index)
}
pub fn save_to(root: &Path, key: &str, index: &FaissStore) -> Result<(), String> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let target = root.join(key);
    let tmp = root.join(format!(".tmp-{}", format!("{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos())));
    fs::create_dir(&tmp).map_err(|e| e.to_string())?;
    let result = (|| {
        let path = tmp.join("data.index");
        index.save(&path)?; index.save_sidecars(&path)?;
        let paths = files(&tmp);
        for p in &paths { fs::File::open(p).and_then(|f| f.sync_all()).map_err(|e| e.to_string())?; }
        let sums = paths.iter().map(|p| digest(p)).collect::<Option<Vec<_>>>().ok_or("checksum failed")?.join("\n");
        let manifest = tmp.join("checksums");
        fs::write(&manifest, sums).map_err(|e| e.to_string())?;
        fs::File::open(&manifest).and_then(|f| f.sync_all()).map_err(|e| e.to_string())?;
        // Immutable generation directory; never overwrite an existing snapshot.
        if target.exists() { return Ok(()); }
        fs::rename(&tmp, &target).map_err(|e| e.to_string())
    })();
    if tmp.exists() { let _ = fs::remove_dir_all(&tmp); }
    result
}
