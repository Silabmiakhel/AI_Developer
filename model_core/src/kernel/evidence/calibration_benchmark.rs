//! Calibration dataset: reachable work labels are offline only.
use super::{csr_storage::CsrStorage, numeric_graph::SharedGraph,
    native_registry::NativeRegistry, interning::NodeId};
use std::{num::NonZeroU64, time::Instant, hint::black_box};

fn stats(mut samples: Vec<u128>)->(u128,u128) {
    samples.sort_unstable();
    (samples[10],samples[19])
}

#[test]
#[ignore]
fn benchmark_calibration_affected() {
    println!("split,nodes,edges,shape,root,degree,cap,engine,reached,reachable_edges,p50_ns,p95_ns");
    for n in [1024usize,8192,32768] {
        for shape in ["chain","tree","layered","star","forest"] {
            let mut graph=SharedGraph::<NativeRegistry>::new(n,n*4,n*8);
            for i in 0..n {
                graph.register(&NonZeroU64::new(u64::MAX-i as u64).unwrap()).unwrap();
            }
            for b in 1..n {
                let parents:Vec<usize>=match shape {
                    "chain"=>vec![b-1],
                    "tree"=>vec![(b-1)/2],
                    "star"=>vec![0],
                    "forest"=>if b%32==0{vec![]}else{vec![b-1]},
                    _=>(b.saturating_sub(4)..b).collect(),
                };
                for a in parents {
                    graph.connect_resolved(NodeId::from_index(a).unwrap(),NodeId::from_index(b).unwrap()).unwrap();
                }
            }
            graph.validate().unwrap();
            let budget=n*64+64;
            let csr=CsrStorage::from_graph(&graph,budget).unwrap();
            for (_scope,index) in [("wide",0),("middle",n/2),("leaf",n-1)] {
                let root=NodeId::from_index(index).unwrap();
                let expected=graph.benchmark_affected_ids(root);
                let f=super::graph_features::extract(&csr,root,n,super::graph_features::Operation::Affected).unwrap();
                let scanned:usize=expected.iter().map(|&id|csr.neighbors(id).unwrap().len()).sum();
                let split=if shape=="star" || shape=="forest" {"holdout"}else{"train"};
                let mut times=[Vec::new(),Vec::new(),Vec::new()];
                for i in 0..24 {
                    for j in 0..3 {
                        let mode=(i+j)%3;
                        let start=Instant::now();
                        let result:Vec<NodeId>=match mode {
                            0=>graph.benchmark_affected_ids(root).into_iter().collect(),
                            1=>csr.affected_sparse(root,n).unwrap(),
                            _=>csr.affected_dense(root,n,budget).unwrap(),
                        };
                        black_box(&result);
                        let elapsed=start.elapsed().as_nanos();
                        assert_eq!(result.len(),expected.len());
                        assert!(result.iter().all(|id| expected.contains(id)));
                        if i>=3 { times[mode].push(elapsed); }
                    }
                }
                for (mode,samples) in ["mutable","sparse","dense"].into_iter().zip(times) {
                    let (p50,p95)=stats(samples);
                    println!("{split},{n},{},{shape},{index},{},{},{mode},{},{scanned},{p50},{p95}",f.edges,f.root_degree,f.visit_cap,expected.len());
                }
            }
        }
    }
}

