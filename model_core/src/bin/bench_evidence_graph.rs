#[path = "../kernel/evidence/graph.rs"]
mod graph;
use graph::DependencyGraph;
use std::time::Instant;
use sysinfo::{System, get_current_pid};

fn rss() -> u64 {
    let s = System::new_all();
    get_current_pid().ok().and_then(|p| s.process(p)).map(|p| p.memory()).unwrap_or(0)
}

fn main() {
    println!("nodes,edges,build_us,validate_us,impact_p50_us,impact_p95_us,order_p50_us,order_p95_us,identity_bytes,rss_before_bytes,rss_after_bytes");
    for n in [1000usize, 10000, 100000] {
        let before = rss();
        let mut g = DependencyGraph::with_identity_budget(n, n-1, n*256);
        let t = Instant::now();
        // Reverse insertion of a binary tree avoids quadratic chain construction.
        for child in (1..n).rev() {
            g.connect(&((child-1)/2).to_string(), &child.to_string()).unwrap();
        }
        let build = t.elapsed().as_micros();
        let t = Instant::now();
        g.validate().unwrap();
        let validate = t.elapsed().as_micros();
        let mut impact = Vec::new();
        let mut order = Vec::new();
        for _ in 0..21 {
            let t = Instant::now();
            let a = g.affected("0");
            impact.push(t.elapsed().as_micros());
            assert_eq!(a.len(), n);
            drop(a);
            let t = Instant::now();
            let o = g.impact_order("0").unwrap();
            order.push(t.elapsed().as_micros());
            assert_eq!(o.len(), n);
            assert_eq!(o.first().unwrap(), "0");
        }
        impact.sort_unstable();
        order.sort_unstable();
        let after = rss();
        println!("{},{},{},{},{},{},{},{},{},{},{}", n,n-1,build,validate,impact[10],impact[19],order[10],order[19],g.identity_bytes(),before,after);
    }
}
