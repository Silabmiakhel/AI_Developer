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
pub fn json() -> String {
    match read() {
        Some(s) => format!("{{\"available\":true,\"rss_bytes\":{},\"cpu_percent\":{},\"peak_sampled_rss\":{},\"samples\":{},\"interval_ms\":1000}}",s.rss_bytes,s.cpu_percent,s.peak_sampled_rss,s.samples),
        None => "{\"available\":false,\"interval_ms\":1000}".into()
    }
}
