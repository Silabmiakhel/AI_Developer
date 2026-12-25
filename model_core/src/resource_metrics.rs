use sysinfo::{System, ProcessesToUpdate, Pid};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

#[derive(Clone, Copy, Default)]
pub struct Sample {
    pub rss_bytes: u64,
    pub cpu_percent: f32,
    pub peak_sampled_rss: u64,
    pub samples: u64,
}
static LATEST: OnceLock<Mutex<Option<Sample>>> = OnceLock::new();
fn latest() -> &'static Mutex<Option<Sample>> { LATEST.get_or_init(|| Mutex::new(None)) }
pub fn read() -> Option<Sample> { *latest().lock().ok()? }
pub fn start() {
    static START: OnceLock<()> = OnceLock::new();
    if START.set(()).is_err() { return; }
    std::thread::spawn(|| {
        let mut sys = System::new();
        let pid = Pid::from_u32(std::process::id());
        let mut sample = Sample::default();
        sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
        loop {
            std::thread::sleep(Duration::from_secs(1));
            sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
            if let Some(p) = sys.process(pid) {
                let cpu = p.cpu_usage();
                if !cpu.is_finite() { continue; }
                sample.rss_bytes = p.memory();
                sample.cpu_percent = cpu;
                sample.peak_sampled_rss = sample.peak_sampled_rss.max(sample.rss_bytes);
                sample.samples += 1;
                if let Ok(mut slot) = latest().lock() { *slot = Some(sample); }
            }
        }
    });
}
/// Parse `nvidia-smi --query-gpu=memory.used,memory.total --format=csv,noheader,nounits`
/// output into (max used MB across GPUs, min total MB across GPUs).
/// Returns None on any unparsable/empty line set (fail-closed for the idle gate).
pub fn parse_gpu_memory_csv(out:&str)->Option<(u64,u64)> {
    let mut max_used:Option<u64>=None;
    let mut min_total:Option<u64>=None;
    for line in out.lines() {
        let mut it=line.split(',');
        let used:u64=it.next()?.trim().parse().ok()?;
        let total:u64=it.next()?.trim().parse().ok()?;
        if it.next().is_some() { return None; }
        max_used=Some(max_used.map_or(used,|m|m.max(used)));
        min_total=Some(min_total.map_or(total,|m|m.min(total)));
    }
    Some((max_used?,min_total?))
}
/// Live GPU memory via nvidia-smi: Some((max_used_mb, min_total_mb)) or None when the
/// tool is missing/fails (the evolution idle gate treats None as "do not start").
pub fn gpu_memory()->Option<(u64,u64)> {
    let out=std::process::Command::new("nvidia-smi")
        .args(["--query-gpu=memory.used,memory.total","--format=csv,noheader,nounits"])
        .output().ok()?;
    if !out.status.success() { return None; }
    parse_gpu_memory_csv(&String::from_utf8_lossy(&out.stdout))
}
/// Convenience for can_start_gpu_training: max used MB across GPUs, None if unknown.
pub fn gpu_memory_used_mb()->Option<u64> { gpu_memory().map(|(used,_)|used) }
#[cfg(test)]
mod gpu_tests {
    use super::parse_gpu_memory_csv;
    #[test] fn parse_gpu_csv() {
        assert_eq!(parse_gpu_memory_csv("120, 8192\n999, 8192\n"),Some((999,8192)));
        assert_eq!(parse_gpu_memory_csv("0,24564"),Some((0,24564)));
        assert_eq!(parse_gpu_memory_csv(""),None);
        assert_eq!(parse_gpu_memory_csv("abc\n"),None);
        assert_eq!(parse_gpu_memory_csv("10, 20, 30\n"),None);
    }
}
pub fn json() -> String {
    match read() {
        Some(s) => format!("{{\"available\":true,\"rss_bytes\":{},\"cpu_percent\":{},\"peak_sampled_rss\":{},\"samples\":{},\"interval_ms\":1000}}",s.rss_bytes,s.cpu_percent,s.peak_sampled_rss,s.samples),
        None => "{\"available\":false,\"interval_ms\":1000}".into()
    }
}
