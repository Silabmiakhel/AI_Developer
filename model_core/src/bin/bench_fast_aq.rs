#[path = "../faiss.rs"]
mod faiss;
use faiss::FaissStore;
#[path = "../faiss/validation.rs"]
mod validation;
use validation::{deterministic_vectors, reference_exact_l2};
use std::time::{Instant, Duration};
use sysinfo::{System, Pid, ProcessesToUpdate};

fn percentile(sorted: &[f64], p: f64) -> f64 {
    sorted[((p * sorted.len() as f64).ceil() as usize).max(1).min(sorted.len()) - 1]
}
fn normalize(v: &mut [f32]) {
    let norm = v.iter().map(|x| (*x as f64).powi(2)).sum::<f64>().sqrt();
    if norm > 0.0 { for x in v { *x = (*x as f64 / norm) as f32; } }
}
fn main() -> Result<(), String> {
    let dim = 384;
    let queries = 100;
    println!("vectors,dim,queries,build_ms,p50_us,p95_us,p99_us,recall_at_2,raw_vector_bytes,rss_bytes,cpu_percent,search_sample_seconds");
    for n in [100usize, 1000, 10000] {
        let mut corpus = deterministic_vectors(n, dim, 42);
        for v in corpus.chunks_mut(dim) { normalize(v); }
        let ids: Vec<String> = (0..n).map(|i| i.to_string()).collect();
        let start = Instant::now();
        let mut index = FaissStore::new(dim)?;
        index.add(&corpus, &ids)?;
        let build_ms = start.elapsed().as_secs_f64()*1000.0;
        let mut times = Vec::new();
        let mut matches = 0;
        for i in 0..queries+10 {
            let mut q = deterministic_vectors(1, dim, 1000+i as u64);
            normalize(&mut q);
            let start = Instant::now();
            let hits = index.search(&q, 2)?;
            let elapsed = start.elapsed().as_secs_f64()*1e6;
            if i < 10 { continue; }
            times.push(elapsed);
            let expected = reference_exact_l2(&corpus, dim, &q, 2);
            matches += hits.iter().filter(|(id,_)| expected.iter().any(|(j,_)| &ids[*j] == id)).count();
        }
        // Separate sustained search phase: excludes the brute-force reference workload.
        let pid = Pid::from_u32(std::process::id());
        let mut sys = System::new();
        let q = &corpus[..dim];
        sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
        let phase = Instant::now();
        while phase.elapsed() < Duration::from_secs(2) {
            std::hint::black_box(index.search(q, 2)?);
        }
        sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
        let seconds = phase.elapsed().as_secs_f64();
        let (rss,cpu) = sys.process(pid).map(|p| (p.memory().to_string(), p.cpu_usage().to_string())).unwrap_or_else(|| ("NA".into(),"NA".into()));
        times.sort_by(f64::total_cmp);
        println!("{n},{dim},{queries},{build_ms:.3},{:.3},{:.3},{:.3},{:.6},{},{rss},{cpu},{seconds:.3}", percentile(&times,0.50),percentile(&times,0.95),percentile(&times,0.99),matches as f64/(queries*2) as f64,n*dim*4);
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn nearest_rank() { assert_eq!(percentile(&[1.,2.,3.,4.],0.95),4.); }
}
