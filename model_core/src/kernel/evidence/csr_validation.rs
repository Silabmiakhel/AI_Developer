//! TEST-UEGDI-035: independent closure and topological constraints.
use super::{csr_storage::CsrStorage, numeric_graph::NumericGraph, interning::NodeId};

#[test]
fn csr_paths_match_independent_closure() {
    const N:usize=24;
    for seed in 1..=16u64 {
        let mut state=seed;
        let mut graph=NumericGraph::new(N,N*N,N*8);
        let keys:Vec<_>=(0..N).map(|i| format!("n{i}")).collect();
        for key in &keys { graph.register(key).unwrap(); }
        let mut direct=[[false;N];N];
        let mut closure=direct;
        for _ in 0..256 {
            state=state.wrapping_mul(6364136223846793005).wrapping_add(1);
            let a=((state>>32) as usize)%N;
            let b=((state>>48) as usize)%N;
            if a==b || closure[b][a] { continue; }
            graph.connect(&keys[a],&keys[b]).unwrap();
            direct[a][b]=true;
            closure=direct;
            for k in 0..N { for i in 0..N { for j in 0..N {
                closure[i][j] |= closure[i][k] && closure[k][j];
            }}}
        }
        let csr=CsrStorage::from_graph(&graph,8192).unwrap();
        assert_eq!(csr.edge_count(),direct.iter().flatten().filter(|&&v|v).count());
        for i in 0..N {
            let root=NodeId::from_index(i).unwrap();
            let sparse=csr.affected_sparse(root,N).unwrap();
            let dense=csr.affected_dense(root,N,8192).unwrap();
            let order=csr.impact_order_dense(root,N,8192).unwrap();
            let mutable=graph.affected(&keys[i]);
            let expected=1+closure[i].iter().filter(|&&v|v).count();
            assert_eq!(sparse,dense);
            assert_eq!((dense.len(),order.len(),mutable.len()),(expected,expected,expected));
            let mut ranks=[None;N];
            for (rank,id) in order.iter().enumerate() {
                assert!(ranks[id.index()].replace(rank).is_none());
            }
            for j in 0..N {
                let reachable=i==j || closure[i][j];
                assert_eq!(dense.contains(&NodeId::from_index(j).unwrap()),reachable);
                assert_eq!(mutable.contains(&keys[j]),reachable);
                assert_eq!(ranks[j].is_some(),reachable);
                if let Some(a)=ranks[j] {
                    for k in 0..N {
                        if direct[j][k] { assert!(a<ranks[k].unwrap()); }
                    }
                }
            }
        }
    }
}

#[test]
fn exact_payload_and_workspace_boundaries() {
    let id=|i| NodeId::from_index(i).unwrap();
    let payload=3*std::mem::size_of::<usize>()+std::mem::size_of::<NodeId>();
    assert!(CsrStorage::from_rows(2,1,payload-1,[vec![id(1)],vec![]]).is_err());
    let g=CsrStorage::from_rows(2,1,payload,[vec![id(1)],vec![]]).unwrap();
    let bfs=8+2*std::mem::size_of::<NodeId>();
    assert_eq!(g.affected_dense(id(0),2,bfs-1),Err("workspace budget"));
    assert_eq!(g.affected_dense(id(0),2,bfs).unwrap().len(),2);
    let order=bfs+2*std::mem::size_of::<usize>()+2*std::mem::size_of::<NodeId>();
    assert_eq!(g.impact_order_dense(id(0),2,order-1),Err("workspace budget"));
    assert_eq!(g.impact_order_dense(id(0),2,order).unwrap().len(),2);
}
