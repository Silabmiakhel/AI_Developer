//! BENCH-UEGDI-037: process RSS checkpoints, not peak or allocator accounting.
use super::{csr_storage::CsrStorage, numeric_graph::SharedGraph,
    native_registry::NativeRegistry, interning::NodeId};
use std::{num::NonZeroU64,hint::black_box};
use sysinfo::{System,get_current_pid};

fn rss()->u64 {
    let s=System::new_all();
    s.process(get_current_pid().unwrap()).unwrap().memory()
}

#[test]
#[ignore]
fn benchmark_csr_resident_memory() {
    let n:usize=std::env::var("MADAR_BENCH_NODES").unwrap().parse().unwrap();
    let shape=std::env::var("MADAR_BENCH_SHAPE").unwrap();
    let mode=std::env::var("MADAR_BENCH_CSR_MODE").unwrap();
    assert!([10000,100000].contains(&n));
    assert!(["tree","layered"].contains(&shape.as_str()));
    assert!(["mutable","csr","sparse","dense","order"].contains(&mode.as_str()));
    let key=|i:usize| NonZeroU64::new(u64::MAX-i as u64).unwrap();
    let before=rss();
    let mut graph=SharedGraph::<NativeRegistry>::new(n,n*4,n*8);
    for i in 0..n { graph.register(&key(i)).unwrap(); }
    for b in 1..n {
        let parents:Vec<usize>=if shape=="tree" {vec![(b-1)/2]}
            else {(b.saturating_sub(4)..b).collect()};
        for a in parents {
            graph.connect_resolved(NodeId::from_index(a).unwrap(),NodeId::from_index(b).unwrap()).unwrap();
        }
    }
    graph.validate().unwrap();
    let report=graph.memory_report().unwrap();
    let graph_rss=rss();
    let mut snapshot_rss=graph_rss;
    let mut result_rss=graph_rss;
    let mut released_rss=graph_rss;
    let mut result_len=0;
    let payload=(n+1)*std::mem::size_of::<usize>()+report.edges*std::mem::size_of::<NodeId>();
    if mode!="mutable" {
        let csr=CsrStorage::from_graph(&graph,n*64+64).unwrap();
        snapshot_rss=rss();
        if mode!="csr" {
            let root=NodeId::from_index(0).unwrap();
            let result=match mode.as_str() {
                "sparse"=>csr.affected_sparse(root,n).unwrap(),
                "dense"=>csr.affected_dense(root,n,n*64+64).unwrap(),
                _=>csr.impact_order_dense(root,n,n*64+64).unwrap(),
            };
            result_len=result.len();
            assert_eq!(result_len,n);
            result_rss=rss();
            black_box(&result);
            drop(result);
        } else { result_rss=snapshot_rss; }
        black_box(&graph);
        drop(graph);
        released_rss=rss();
        black_box(&csr);
    } else { black_box(&graph); }
    println!("CSR_RSS,{n},{shape},{mode},{},{before},{graph_rss},{snapshot_rss},{result_rss},{released_rss},{payload},{result_len}",report.edges);
}
