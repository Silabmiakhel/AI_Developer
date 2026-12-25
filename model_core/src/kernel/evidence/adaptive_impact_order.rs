//! OPT-07.F.6.3: test-only adaptive induced topological order.
use super::{csr_storage::CsrStorage,interning::NodeId,micro_probe_resume::{probe,Probe},
 resource_ledger::{ResourceLedger,Reservation},workspace_accounting::dense_order_memory};
use std::sync::Arc;
const K:usize=32;
#[derive(Debug,Copy,Clone,PartialEq,Eq)]
pub(super) enum Route{Leaf,Stack,Dense}
pub(super) enum Order{Inline{nodes:[NodeId;K],len:usize,route:Route},Heap{nodes:Vec<NodeId>,_lease:Reservation}}
impl Order{
    pub(super) fn as_slice(&self)->&[NodeId]{match self{Self::Inline{nodes,len,..}=>&nodes[..*len],Self::Heap{nodes,..}=>nodes}}
    pub(super) fn route(&self)->Route{match self{Self::Inline{route,..}=>*route,Self::Heap{..}=>Route::Dense}}
}
// FN-UEGDI-077: FIFO Kahn over a complete probe closure, no heap.
fn stack_order(g:&CsrStorage,p:&Probe)->Result<Order,&'static str>{
    let nodes=&p.nodes[..p.len];
    let local=|id:NodeId|nodes.iter().position(|&v|v==id).ok_or("reachability mismatch");
    let mut degree=[0u8;K];
    for &id in nodes{
        for &child in g.neighbors(id).ok_or("unknown node")?{
            let d=&mut degree[local(child)?];*d=d.checked_add(1).ok_or("degree overflow")?;
        }
    }
    let mut order=[nodes[0];K];let mut len=0;
    for (i,&id) in nodes.iter().enumerate(){if degree[i]==0{order[len]=id;len+=1;}}
    let mut cursor=0;
    while cursor<len{
        let id=order[cursor];cursor+=1;
        for &child in g.neighbors(id).ok_or("unknown node")?{
            let d=&mut degree[local(child)?];*d=d.checked_sub(1).ok_or("degree underflow")?;
            if *d==0{if len==p.len{return Err("order overflow");}order[len]=child;len+=1;}
        }
    }
    if len!=p.len{return Err("cycle");}
    Ok(Order::Inline{nodes:order,len,route:Route::Stack})
}
// FN-UEGDI-078: leaf/stack/dense dispatch with full order admission.
pub(super) fn adaptive(g:&CsrStorage,root:NodeId,limit:usize,l:&Arc<ResourceLedger>)->Result<Order,&'static str>{
    let row=g.neighbors(root).ok_or("unknown root")?;
    let cap=limit.min(g.node_count());if cap==0{return Err("visit limit");}
    if row.is_empty(){return Ok(Order::Inline{nodes:[root;K],len:1,route:Route::Leaf});}
    let p=probe(g,root,limit)?;
    if p.cursor==p.len{return stack_order(g,&p);}
    let memory=dense_order_memory(g.node_count(),limit)?;
    let lease=l.reserve(memory.admission_bytes).ok_or("workspace budget")?;
    let affected=g.resume_dense(&p.nodes[..p.len],p.cursor,p.edge,cap,memory.bfs_phase_bytes)?;
    let nodes=g.finish_impact_order(affected)?;
    Ok(Order::Heap{nodes,_lease:lease})
}
fn id(i:usize)->NodeId{NodeId::from_index(i).unwrap()}
fn graph(n:usize,r:usize,shape:usize)->CsrStorage{
    let mut a=vec![Vec::new();n];
    for i in 1..r{
        match shape{
            0=>a[i-1].push(id(i)),
            1=>a[(i-1)/2].push(id(i)),
            _=>{a[i-1].push(id(i));if i>=2{a[i-2].push(id(i));}}
        }
    }
    let e=a.iter().map(Vec::len).sum();
    CsrStorage::from_rows(n,e,n*64+64,a).unwrap()
}
// Independent closure and rank check, outside timing.
fn validate(g:&CsrStorage,root:NodeId,order:&[NodeId]){
    let mut seen=vec![false;g.node_count()];let mut pending=vec![root];seen[root.index()]=true;
    while let Some(v)=pending.pop(){for &c in g.neighbors(v).unwrap(){if !seen[c.index()]{seen[c.index()]=true;pending.push(c);}}}
    let mut rank=vec![usize::MAX;g.node_count()];
    for (i,&v) in order.iter().enumerate(){assert!(seen[v.index()]);assert_eq!(rank[v.index()],usize::MAX);rank[v.index()]=i;}
    for (i,&v) in seen.iter().enumerate(){assert_eq!(v,rank[i]!=usize::MAX);if v{for &c in g.neighbors(id(i)).unwrap(){assert!(rank[i]<rank[c.index()]);}}}
}
#[test]
fn adaptive_impact_order_contracts(){
    for r in [1,2,8,31,32,33,65]{
        for shape in 0..3{
            let g=graph(128,r,shape);let bytes=dense_order_memory(128,128).unwrap().admission_bytes;
            let l=ResourceLedger::new(bytes);
            let o=adaptive(&g,id(0),128,&l).unwrap();
            assert_eq!(o.as_slice(),g.impact_order_dense(id(0),128,bytes).unwrap());
            validate(&g,id(0),o.as_slice());
            assert_eq!(o.route(),if r==1{Route::Leaf}else if r<=32{Route::Stack}else{Route::Dense});
            assert_eq!(l.reserved(),if r>32{bytes}else{0});drop(o);assert_eq!(l.reserved(),0);
            assert!(adaptive(&g,id(0),r-1,&l).is_err());
            let low=ResourceLedger::new(if r>32{bytes-1}else{0});
            assert_eq!(adaptive(&g,id(0),128,&low).is_ok(),r<=32);
            assert_eq!(low.reserved(),0);
        }
    }
    // Dense edge-cap promotion even though reachable set fits 32.
    let g=CsrStorage::from_rows(32,496,4096,(0..32).map(|i|(i+1..32).map(id))).unwrap();
    let l=ResourceLedger::new(100000);
    let o=adaptive(&g,id(0),32,&l).unwrap();assert_eq!(o.route(),Route::Dense);validate(&g,id(0),o.as_slice());drop(o);
    // Cycles in both routes.
    for n in [2,33]{
        let g=CsrStorage::from_rows(n,n,n*64,(0..n).map(|i|[id((i+1)%n)])).unwrap();
        assert!(matches!(adaptive(&g,id(0),n,&l),Err("cycle")));assert_eq!(l.reserved(),0);
    }
    // External incoming edge must not affect induced order; BFS differs from Kahn.
    let g=CsrStorage::from_rows(5,5,256,[vec![id(1),id(2)],vec![id(3)],vec![id(1)],vec![],vec![id(1)]]).unwrap();
    let o=adaptive(&g,id(0),5,&l).unwrap();assert_eq!(o.as_slice(),&[id(0),id(2),id(1),id(3)]);
    assert!(matches!(adaptive(&g,id(5),5,&l),Err("unknown root")));
}
#[test]
#[ignore]
fn benchmark_adaptive_impact_order(){
    use std::{time::Instant,hint::black_box};
    adaptive_impact_order_contracts();
    println!("nodes,reached,shape,route,adaptive_p50_ns,accounted_dense_p50_ns,original_dense_p50_ns,adaptive_p95_ns,accounted_dense_p95_ns,original_dense_p95_ns");
    let mut count=0;
    for n in [1024usize,10000,100000]{
        for r in [1,2,4,8,16,31,32,33,64,128,n]{
            for shape in 0..3{
                let g=graph(n,r,shape);
                let bytes=dense_order_memory(n,n).unwrap().admission_bytes;
                let l=ResourceLedger::new(bytes);
                let expected=g.impact_order_dense(id(0),n,bytes).unwrap();validate(&g,id(0),&expected);
                let mut times:[Vec<u64>;3]=std::array::from_fn(|_|Vec::new());
                let mut route=Route::Leaf;
                for i in 0..24{for j in 0..3{
                    let mode=(i+j)%3;let start=Instant::now();
                    let ns=if mode==0{
                        let o=adaptive(&g,id(0),n,&l).unwrap();black_box(o.as_slice());
                        let ns=start.elapsed().as_nanos() as u64;assert_eq!(o.as_slice(),expected);route=o.route();ns
                    }else{
                        let _lease=if mode==1{Some(l.reserve(bytes).unwrap())}else{None};
                        let o=g.impact_order_dense(id(0),n,bytes).unwrap();black_box(&o);
                        let ns=start.elapsed().as_nanos() as u64;assert_eq!(o,expected);ns
                    };
                    assert_eq!(l.reserved(),0);if i>=3{times[mode].push(ns);}
                }}
                for t in &mut times{t.sort_unstable();}
                println!("{n},{r},{shape},{route:?},{},{},{},{},{},{}",times[0][10],times[1][10],times[2][10],times[0][19],times[1][19],times[2][19]);count+=1;
            }
        }
    }
    assert_eq!(count,99);
}
