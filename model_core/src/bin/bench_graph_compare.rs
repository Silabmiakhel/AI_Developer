#[path = "../kernel/evidence/registry_contract.rs"]
mod registry_contract;
#[path = "../kernel/evidence/registry_contract.rs"]
mod registry_contract;
#[path="../kernel/evidence/graph.rs"] mod graph;
#[path="../kernel/evidence/interning.rs"] mod interning;
#[path="../kernel/evidence/numeric_graph.rs"] mod numeric_graph;
use std::time::Instant;
use sysinfo::{System,get_current_pid};

fn rss() -> u64 {
    let s=System::new_all();
    get_current_pid().ok().and_then(|p|s.process(p)).map(|p|p.memory()).unwrap_or(0)
}
fn main() {
    let args:Vec<String>=std::env::args().collect();
    assert!((4..=6).contains(&args.len()),"usage: bench_graph_compare string|numeric|bulk tree|chain|layered N [ordered|shuffled] [recovery_interval]");
    let registration = args.get(4).map(String::as_str).unwrap_or("ordered");
    assert!(matches!(registration,"ordered"|"shuffled"));
    let interval:usize = args.get(5).map(|s|s.parse().unwrap()).unwrap_or(0);
    let engine=&args[1];
    let shape=&args[2];
    let n:usize=args[3].parse().unwrap();
    assert!((16..=100000).contains(&n));
    let names:Vec<String>=(0..n).map(|i|format!("{:0128x}",i)).collect();
    let mut edges=Vec::new();
    for b in (1..n).rev() {
        match shape.as_str() {
            "tree"=>edges.push(((b-1)/2,b)),
            "chain"=>edges.push((b-1,b)),
            "layered"=> {
                let start=(b/8)*8;
                if start==0 { edges.push((0,b)); }
                else { for a in start-8..start { edges.push((a,b)); } }
            }
            _=>panic!("unknown shape")
        }
    }
    let mut registration_ids:Vec<usize>=(0..n).collect();
    if registration == "shuffled" {
        let mut state=42u64;
        for i in (1..n).rev() {
            state=state.wrapping_mul(6364136223846793005).wrapping_add(1);
            registration_ids.swap(i,((state>>32) as usize)%(i+1));
        }
    }
    let before=rss();
    let t=Instant::now();
    macro_rules! measure {
        ($g:expr,$payload:expr) => {{
            let build=t.elapsed().as_micros();
            let resident=rss();
            let mut a=Vec::new(); let mut o=Vec::new();
            for i in 0..22 {
                let t=Instant::now();
                let result=$g.affected(&names[0]);
                let elapsed=t.elapsed().as_micros();
                assert_eq!(result.len(),n);
                drop(result);
                if i>0 {a.push(elapsed);}
                let t=Instant::now();
                let result=$g.impact_order(&names[0]).unwrap();
                let elapsed=t.elapsed().as_micros();
                assert_eq!(result.len(),n);
                assert_eq!(result[0],names[0]);
                if i>0 {o.push(elapsed);}
            }
            a.sort_unstable();o.sort_unstable();
            // Validate outside timed samples and after the final RSS measurement.
            let payload=$payload;
            let after=rss();
            $g.validate().expect("benchmark graph failed structural validation");
            println!("registration={},recovery_interval={}",registration,interval);
            println!("engine,shape,nodes,edges,build_us,impact_p50_us,impact_p95_us,order_p50_us,order_p95_us,payload_bytes,rss_before,rss_built,rss_after");
            println!("{},{},{},{},{},{},{},{},{},{},{},{},{}",engine,shape,n,edges.len(),build,a[10],a[19],o[10],o[19],payload,before,resident,after);
        }}
    }
    match engine.as_str() {
        "string"=> {
            let mut g=graph::DependencyGraph::with_identity_budget(n,edges.len(),usize::MAX);
            for &(a,b) in &edges {g.connect(&names[a],&names[b]).unwrap();}
            measure!(g,g.identity_bytes());
        }
        "bulk"=> {
            let g=numeric_graph::NumericGraph::from_batch(
                n,edges.len(),n*128,usize::MAX,
                registration_ids.iter().map(|&i|names[i].as_str()),
                edges.iter().map(|&(a,b)|(names[a].as_str(),names[b].as_str())),
            ).unwrap();
            measure!(g,{let m=g.memory_report().unwrap();m.identity_bytes+m.edge_payload_bytes});
        }
        "numeric"=> {
            let mut g=numeric_graph::NumericGraph::new(n,edges.len(),n*128);
            g.set_rebuild_interval(interval);
            for &i in &registration_ids {g.register(&names[i]).unwrap();}
            for &(a,b) in &edges {g.connect(&names[a],&names[b]).unwrap();}
            measure!(g,{let m=g.memory_report().unwrap();m.identity_bytes+m.edge_payload_bytes});
        }
        _=>panic!("unknown engine")
    }
}
