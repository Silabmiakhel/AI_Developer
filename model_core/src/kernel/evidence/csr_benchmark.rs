//! BENCH-UEGDI-035: prebuilt graph, paired traversal, separate export timing.
use super::{csr_storage::CsrStorage, numeric_graph::SharedGraph,
    native_registry::NativeRegistry, interning::NodeId};
use std::{num::NonZeroU64, time::Instant, hint::black_box};

fn stats(mut samples: Vec<u128>)->(u128,u128) {
    samples.sort_unstable();
    (samples[10],samples[19])
}

#[test]
#[ignore]
fn benchmark_csr_traversal() {
    println!("nodes,shape,scope,engine,reached,p50_ns,p95_ns");
    for n in [1000usize,10000,100000] {
        for shape in ["chain","tree","layered"] {
            let mut graph=SharedGraph::<NativeRegistry>::new(n,n*4,n*8);
            for i in 0..n {
                graph.register(&NonZeroU64::new(u64::MAX-i as u64).unwrap()).unwrap();
            }
            for b in 1..n {
                let parents:Vec<usize>=match shape {
                    "chain"=>vec![b-1],
                    "tree"=>vec![(b-1)/2],
                    _=>(b.saturating_sub(4)..b).collect(),
                };
                for a in parents {
                    graph.connect_resolved(NodeId::from_index(a).unwrap(),NodeId::from_index(b).unwrap()).unwrap();
                }
            }
            graph.validate().unwrap();
            let budget=n*64+64;
            let mut builds=Vec::new();
            for i in 0..24 {
                let start=Instant::now();
                let csr=CsrStorage::from_graph(&graph,budget).unwrap();
                let elapsed=start.elapsed().as_nanos();
                assert_eq!(csr.edge_count(),graph.memory_report().unwrap().edges);
                black_box(&csr);
                if i>=3 { builds.push(elapsed); }
            }
            let (p50,p95)=stats(builds);
            println!("{n},{shape},all,export,0,{p50},{p95}");
            let csr=CsrStorage::from_graph(&graph,budget).unwrap();
            for (scope,index) in [("wide",0),("middle",n/2),("leaf",n-1)] {
                let root=NodeId::from_index(index).unwrap();
                let expected=graph.benchmark_affected_ids(root);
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
                    println!("{n},{shape},{scope},{mode},{},{p50},{p95}",expected.len());
                }
            }
        }
    }
}

/// BENCH-UEGDI-036: compare induced topological order with native-key output.
#[test]
#[ignore]
fn benchmark_csr_topological_order() {
    println!("nodes,shape,scope,engine,reached,p50_ns,p95_ns");
    for n in [1000usize,10000,100000] {
        for shape in ["chain","tree","layered"] {
            let keys:Vec<_>=(0..n).map(|i| NonZeroU64::new(u64::MAX-i as u64).unwrap()).collect();
            let mut graph=SharedGraph::<NativeRegistry>::new(n,n*4,n*8);
            for key in &keys { graph.register(key).unwrap(); }
            for b in 1..n {
                let parents:Vec<usize>=match shape {
                    "chain"=>vec![b-1],
                    "tree"=>vec![(b-1)/2],
                    _=>(b.saturating_sub(4)..b).collect(),
                };
                for a in parents {
                    graph.connect_resolved(NodeId::from_index(a).unwrap(),NodeId::from_index(b).unwrap()).unwrap();
                }
            }
            let budget=n*64+64;
            let csr=CsrStorage::from_graph(&graph,budget).unwrap();
            for (scope,index) in [("wide",0),("middle",n/2),("leaf",n-1)] {
                let root=NodeId::from_index(index).unwrap();
                let expected=graph.benchmark_affected_ids(root);
                let mut times=[Vec::new(),Vec::new()];
                for i in 0..24 {
                    for j in 0..2 {
                        let mode=(i+j)%2;
                        let start=Instant::now();
                        let result:Vec<NonZeroU64>=if mode==0 {
                            graph.impact_order(&keys[index]).unwrap()
                        } else {
                            csr.impact_order_dense(root,n,budget).unwrap().into_iter()
                                .map(|id| keys[id.index()]).collect()
                        };
                        black_box(&result);
                        let elapsed=start.elapsed().as_nanos();
                        assert_eq!(result.len(),expected.len());
                        let mut ranks=vec![usize::MAX;n];
                        for (rank,key) in result.iter().enumerate() {
                            let id=graph.dense_id(key).unwrap();
                            assert!(expected.contains(&id));
                            assert_eq!(ranks[id.index()],usize::MAX);
                            ranks[id.index()]=rank;
                        }
                        for &id in &expected {
                            for &child in csr.neighbors(id).unwrap() {
                                assert!(ranks[id.index()]<ranks[child.index()]);
                            }
                        }
                        if i>=3 { times[mode].push(elapsed); }
                    }
                }
                for (mode,samples) in ["mutable","dense"].into_iter().zip(times) {
                    let (p50,p95)=stats(samples);
                    println!("{n},{shape},{scope},{mode},{},{p50},{p95}",expected.len());
                }
            }
        }
    }
}
