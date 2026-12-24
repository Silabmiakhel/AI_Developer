//! BENCH-UEGDI-024: compare legacy, typed hex, and binary identity.
#[path = "../kernel/evidence/identity/mod.rs"]
mod identity;
use identity::EvidenceIdentity;
use blake2::{Blake2b512, Digest};
use std::{hint::black_box, time::Instant};

fn legacy(book: &str, chunk: &str, body: &str) -> String {
    let mut h = Blake2b512::new();
    h.update(b"madar-evidence-v1");
    for field in [book, chunk, body] {
        h.update((field.len() as u64).to_be_bytes());
        h.update(field.as_bytes());
    }
    format!("{:x}", h.finalize())
}

fn measure<T>(mut f: impl FnMut() -> T, iterations: usize) -> f64 {
    let start = Instant::now();
    for _ in 0..iterations {
        black_box(f());
    }
    start.elapsed().as_secs_f64() * 1e9 / iterations as f64
}

fn main() {
    println!("body_bytes,mode,p50_ns_per_op,p95_ns_per_op,output_bytes");
    for size in [128, 1024, 8192, 65536] {
        let body = "متن".repeat(size / 6) + &"x".repeat(size % 6);
        let book = "book";
        let chunk = "chunk";
        let id = EvidenceIdentity::derive(book, chunk, &body);
        let hex = legacy(book, chunk, &body);
        assert_eq!(id.to_hex(), hex);
        assert_eq!(EvidenceIdentity::from_hex(&hex), Ok(id));
        assert_eq!(EvidenceIdentity::from_bytes(*id.as_bytes()), id);
        let n = (8_388_608 / size).clamp(128, 8192);
        let mut samples = [Vec::new(), Vec::new(), Vec::new()];
        for round in 0..22 {
            for offset in 0..3 {
                let mode = (round + offset) % 3;
                let ns = match mode {
                    0 => measure(|| legacy(black_box(book), black_box(chunk), black_box(body.as_str())), n),
                    1 => measure(|| EvidenceIdentity::derive(black_box(book), black_box(chunk), black_box(body.as_str())).to_hex(), n),
                    _ => measure(|| EvidenceIdentity::derive(black_box(book), black_box(chunk), black_box(body.as_str())), n),
                };
                if round > 0 { samples[mode].push(ns); }
            }
        }
        for (mode, values) in samples.iter_mut().enumerate() {
            values.sort_by(f64::total_cmp);
            println!("{},{},{:.2},{:.2},{}", body.len(), ["legacy_hex","typed_hex","binary"][mode], values[10], values[19], [128,128,64][mode]);
        }
    }
}
