//! OPT-07.F.6-R1: isolated Affected prototype; policy is configurable, frozen during evaluation, not learned.
use super::{csr_storage::CsrStorage,interning::NodeId,resource_ledger::{ResourceLedger,Reservation},workspace_accounting::dense_bfs_memory};
use std::{sync::Arc,mem::size_of};
const K:usize=32;
const EDGE_CAP:usize=128;
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(super) enum Route{Inline,Sparse,Dense}
pub(super) struct Probe{pub(super) nodes:[NodeId;K],pub(super) len:usize,pub(super) cursor:usize,pub(super) edge:usize,scanned:usize}
pub(super) fn probe(g:&CsrStorage,root:NodeId,limit:usize)->Result<Probe,&'static str>{
    if g.neighbors(root).is_none(){return Err("unknown root");}
    let cap=limit.min(g.node_count());if cap==0{return Err("visit limit");}
    let mut p=Probe{nodes:[root;K],len:1,cursor:0,edge:0,scanned:0};
    'probe:while p.cursor<p.len{
        let row=g.neighbors(p.nodes[p.cursor]).ok_or("unknown node")?;
        while p.edge<row.len(){
            if p.scanned==EDGE_CAP{break 'probe;}
            let child=row[p.edge];p.scanned+=1;
            if !p.nodes[..p.len].contains(&child){
                if p.len==cap{return Err("visit limit");}
                if p.len==K{break 'probe;}
                p.nodes[p.len]=child;p.len+=1;
            }
            p.edge+=1;
        }
        p.cursor+=1;p.edge=0;
    }
    Ok(p)
}
struct Output{nodes:Vec<NodeId>,_lease:Reservation}
enum Nodes{Inline(Probe),Heap(Output)}
pub(super) struct ResultNodes{nodes:Nodes,pub(super) route:Route,discovered:usize,scanned:usize}
impl ResultNodes{
    pub(super) fn as_slice(&self)->&[NodeId]{match &self.nodes{Nodes::Inline(p)=>&p.nodes[..p.len],Nodes::Heap(o)=>&o.nodes}}
}
fn allocated<T:Copy>(n:usize,value:T)->Result<Vec<T>,&'static str>{
    let mut v=Vec::new();v.try_reserve_exact(n).map_err(|_|"allocation")?;v.resize(n,value);Ok(v)
}
// Sparse membership uses a growing, explicitly accounted open-address table.
// Queue capacity is reserved once; table growth accounts old and new simultaneously.
struct Table{slots:Vec<Option<NodeId>>,_lease:Reservation,len:usize}
impl Table{
    fn new(n:usize,l:&Arc<ResourceLedger>)->Result<Self,&'static str>{
        let bytes=n.checked_mul(size_of::<Option<NodeId>>()).ok_or("overflow")?;
        let lease=l.reserve(bytes).ok_or("workspace budget")?;
        Ok(Self{slots:allocated(n,None)?,_lease:lease,len:0})
    }
    fn position(&self,id:NodeId)->usize{
        let mut i=(id.index().wrapping_mul(0x9e3779b1))&(self.slots.len()-1);
        while let Some(v)=self.slots[i]{if v==id{break;}i=(i+1)&(self.slots.len()-1);}
        i
    }
    fn insert(&mut self,id:NodeId,l:&Arc<ResourceLedger>)->Result<bool,&'static str>{
        let i=self.position(id);if self.slots[i].is_some(){return Ok(false);}
        if self.len>=self.slots.len()/2{
            let mut next=Self::new(self.slots.len().checked_mul(2).ok_or("overflow")?,l)?;
            for v in self.slots.iter().flatten(){let j=next.position(*v);next.slots[j]=Some(*v);next.len+=1;}
            *self=next;
        }
        let i=self.position(id);self.slots[i]=Some(id);self.len+=1;Ok(true)
    }
}
#[derive(Clone,Copy,Debug)]
pub(super) struct SelectionPolicy{
    pub max_dense_bytes:usize,
    pub max_dense_nodes:usize,
    pub min_discovered:usize,
    pub min_scanned:usize,
}
impl Default for SelectionPolicy{
    fn default()->Self{Self{max_dense_bytes:usize::MAX,max_dense_nodes:usize::MAX,min_discovered:0,min_scanned:0}}
}
impl SelectionPolicy{
    fn permits(&self,g:&CsrStorage,p:&Probe,bytes:usize)->bool{
        g.node_count()<=self.max_dense_nodes && bytes<=self.max_dense_bytes &&
        p.len>=self.min_discovered && p.scanned>=self.min_scanned
    }
}
pub(super) fn run(g:&CsrStorage,root:NodeId,limit:usize,l:&Arc<ResourceLedger>,forced:Option<Route>)->Result<ResultNodes,&'static str>{
    run_policy(g,root,limit,l,forced,&SelectionPolicy::default())
}
pub(super) fn run_policy(g:&CsrStorage,root:NodeId,limit:usize,l:&Arc<ResourceLedger>,forced:Option<Route>,policy:&SelectionPolicy)->Result<ResultNodes,&'static str>{
    let p=probe(g,root,limit)?;
    let cap=limit.min(g.node_count());
    let discovered=p.len;let scanned=p.scanned;
    if p.cursor==p.len{return Ok(ResultNodes{nodes:Nodes::Inline(p),route:Route::Inline,discovered,scanned});}
    let queue_bytes=cap.checked_mul(size_of::<NodeId>()).ok_or("overflow")?;
    let dense= dense_bfs_memory(g.node_count(),cap);
    let admitted=match forced{
        Some(Route::Inline)=>return Err("invalid resume route"),
        Some(Route::Sparse)=>None,
        Some(Route::Dense)=>{
            let bytes=dense?.admission_bytes;
            Some((bytes,l.reserve(bytes).ok_or("workspace budget")?))
        },
        None=>dense.ok().and_then(|m|{
            if policy.permits(g,&p,m.admission_bytes){
                l.reserve(m.admission_bytes).map(|lease|(m.admission_bytes,lease))
            }else{None}
        }),
    };
    let (route,bytes,lease)=match admitted{
        Some((bytes,lease))=>(Route::Dense,bytes,lease),
        None=>(Route::Sparse,queue_bytes,l.reserve(queue_bytes).ok_or("workspace budget")?),
    };
    let q=match route{
        Route::Dense=>g.resume_dense(&p.nodes[..p.len],p.cursor,p.edge,cap,bytes)?,
        Route::Sparse=>resume_sparse(g,&p,cap,l)?,
        Route::Inline=>return Err("invalid resume route"),
    };
    Ok(ResultNodes{nodes:Nodes::Heap(Output{nodes:q,_lease:lease}),route,discovered,scanned})
}
// FN-UEGDI-075: specialized sparse continuation, no per-edge engine dispatch.
fn resume_sparse(g:&CsrStorage,p:&Probe,cap:usize,l:&Arc<ResourceLedger>)->Result<Vec<NodeId>,&'static str>{
    let mut q=Vec::new();q.try_reserve_exact(cap).map_err(|_|"queue allocation")?;
    q.extend_from_slice(&p.nodes[..p.len]);
    let mut table=Table::new(64,l)?;
    for &id in &q{table.insert(id,l)?;}
    let row=g.neighbors(q[p.cursor]).ok_or("unknown node")?;
    for &child in row.get(p.edge..).ok_or("invalid probe edge")?{
        if table.insert(child,l)?{if q.len()==cap{return Err("visit limit");}q.push(child);}
    }
    let mut cursor=p.cursor+1;
    while cursor<q.len(){
        let row=g.neighbors(q[cursor]).ok_or("unknown node")?;
        cursor+=1;
        for &child in row{
            if table.insert(child,l)?{if q.len()==cap{return Err("visit limit");}q.push(child);}
        }
    }
    Ok(q)
}
#[test]
fn micro_probe_boundaries(){
    let id=|i|NodeId::from_index(i).unwrap();
    for n in [1,31,32,33,65]{
        let g=CsrStorage::from_rows(n,n-1,n*32,(0..n).map(|i|(i+1..(i+2).min(n)).map(id))).unwrap();
        let l=ResourceLedger::new(100000);
        for route in [Route::Sparse,Route::Dense]{
            let r=run(&g,id(0),n,&l,Some(route)).unwrap();
            assert_eq!(r.as_slice(),g.affected_sparse(id(0),n).unwrap());
            assert_eq!(r.route,if n<=32{Route::Inline}else{route});
            drop(r);assert_eq!(l.reserved(),0);
        }
        if n>1{assert!(run(&g,id(0),n-1,&l,None).is_err());}
        if n>32{assert!(run(&g,id(0),n,&ResourceLedger::new(0),None).is_err());}
    }
    let n=32;
    let g=CsrStorage::from_rows(n,n*(n-1)/2,4096,(0..n).map(|i|(i+1..n).map(id))).unwrap();
    let l=ResourceLedger::new(100000);
    for route in [Route::Sparse,Route::Dense]{
        let r=run(&g,id(0),n,&l,Some(route)).unwrap();
        assert_eq!(r.scanned,128);assert_eq!(r.as_slice(),g.affected_sparse(id(0),n).unwrap());
        drop(r);assert_eq!(l.reserved(),0);
    }
}
#[test]
#[ignore]
fn benchmark_micro_probe_resume(){
    use std::{time::Instant,hint::black_box};
    // Exact BENCH-050 topology generator copied without changing original module.
    for n in [512usize,1024,8192,32768,65536]{
        for shape in 0..4{
            let mut a=vec![Vec::new();n];
            for b in 1..n{
                let parents=match shape{0=>match b%3{1=>vec![b-1],2=>vec![b-2],_=>vec![b-2,b-1]},1=>if b%2==0{vec![b-2]}else{vec![b-1]},2=>if b<2{vec![]}else{vec![2*(b/2-1),2*(b/2-1)+1]},_=>if b>=17{vec![b-1,b-17]}else{vec![b-1]}};
                for p in parents{a[p].push(NodeId::from_index(b).unwrap());}
            }
            let e=a.iter().map(Vec::len).sum();
            let g=CsrStorage::from_rows(n,e,n*64+64,a.iter().map(|r|r.iter().copied())).unwrap();
            let l=ResourceLedger::new(n*128+4096);
            for root in [0,n/4,n/2,n-1]{
                let id=NodeId::from_index(root).unwrap();
                let expected=g.affected_sparse(id,n).unwrap();
                let mut times:[Vec<u64>;5]=std::array::from_fn(|_|Vec::new());
                let mut info=None;
                for i in 0..24{for j in 0..5{
                    let mode=(i+j)%5;
                    let start=Instant::now();
                    let ns=if mode<3{
                        let r=run(&g,id,n,&l,[None,Some(Route::Sparse),Some(Route::Dense)][mode]).unwrap();
                        black_box(r.as_slice());let ns=start.elapsed().as_nanos() as u64;
                        assert_eq!(r.as_slice(),expected);if mode==0{info=Some((r.route,r.discovered,r.scanned));}ns
                    }else{
                        let r=if mode==3{g.affected_sparse(id,n)}else{g.affected_dense(id,n,n*64+64)}.unwrap();
                        black_box(&r);let ns=start.elapsed().as_nanos() as u64;assert_eq!(r,expected);ns
                    };
                    assert_eq!(l.reserved(),0);if i>=3{times[mode].push(ns);}
                }}
                for t in &mut times{t.sort_unstable();}
                let p50:[u64;5]=std::array::from_fn(|i|times[i][10]);
                let p95:[u64;5]=std::array::from_fn(|i|times[i][19]);
                println!("micro,{shape},{n},{root},{},{info:?},p50={p50:?},p95={p95:?}",expected.len());
            }
        }
    }
}

// FN-UEGDI-079: accounted sparse baseline, starts at root without probing.
// Uses the same table/queue implementation as sparse continuation.
pub(super) fn accounted_sparse(g:&CsrStorage,root:NodeId,limit:usize,l:&Arc<ResourceLedger>)->Result<ResultNodes,&'static str>{
    if g.neighbors(root).is_none(){return Err("unknown root");}
    let cap=limit.min(g.node_count());if cap==0{return Err("visit limit");}
    let p=Probe{nodes:[root;K],len:1,cursor:0,edge:0,scanned:0};
    let bytes=cap.checked_mul(size_of::<NodeId>()).ok_or("overflow")?;
    let lease=l.reserve(bytes).ok_or("workspace budget")?;
    let q=resume_sparse(g,&p,cap,l)?;
    Ok(ResultNodes{nodes:Nodes::Heap(Output{nodes:q,_lease:lease}),route:Route::Sparse,discovered:1,scanned:0})
}

#[test]
fn policy_resource_fallback(){
    let n=200003usize;let cap=33;
    let id=|i|NodeId::from_index(i).unwrap();
    let g=CsrStorage::from_rows(n,32,n*32,(0..n).map(|i|(i+1..if i<32{i+2}else{i+1}).map(id))).unwrap();
    let expected=g.affected_sparse(id(0),cap).unwrap();
    let bytes=dense_bfs_memory(n,cap).unwrap().admission_bytes;
    let policy=SelectionPolicy::default();
    for (budget,ceiling,route) in [(bytes,usize::MAX,Route::Dense),(bytes-1,usize::MAX,Route::Sparse),(bytes,bytes-1,Route::Sparse)]{
        let l=ResourceLedger::new(budget);
        let p=SelectionPolicy{max_dense_bytes:ceiling,..policy};
        let r=run_policy(&g,id(0),cap,&l,None,&p).unwrap();
        assert_eq!(r.route,route);assert_eq!(r.as_slice(),expected.as_slice());
        drop(r);assert_eq!(l.reserved(),0);
    }
    let l=ResourceLedger::new(bytes);
    let held=l.reserve(1).unwrap();
    let r=run_policy(&g,id(0),cap,&l,None,&policy).unwrap();
    assert_eq!(r.route,Route::Sparse);drop(r);assert_eq!(l.reserved(),1);drop(held);
    assert_eq!(l.reserved(),0);
    let l=ResourceLedger::new(0);
    assert!(run_policy(&g,id(0),cap,&l,None,&policy).is_err());assert_eq!(l.reserved(),0);
}

 // BENCH-UEGDI-054: fixed paired holdout; no policy fitting on these fixtures.
#[test]
#[ignore]
fn benchmark_f64_r1_policy_holdout(){
    use std::{time::Instant,hint::black_box};
    let id=|i|NodeId::from_index(i).unwrap();
    let new=SelectionPolicy::default();
    // On every incomplete probe either len==K or scanned==EDGE_CAP,
    // so the former local predicate was always true. Reproduce its size gate.
    let old=SelectionPolicy{max_dense_nodes:65536,..new};
    let mut sums=[0u128;2];let mut count=0usize;
    println!("family,n,reached,old_route,new_route,old_p50,new_p50,dense_p50,sparse_p50,old_regret,new_regret");
    for n in [2053usize,24593,73727,147457,262147]{
        for family in 0..4{
            for reach in [1usize,19,33,129,1027,0]{
                let r=if reach==0{n}else{reach.min(n)};
                let mut a=vec![Vec::new();n];
                // Rotate IDs to avoid a contiguous low-ID closure.
                let map=|i:usize|(i+n/3)%n;
                for b in 1..r{
                    let parents=match family{
                        // Mixed-offset ancestry.
                        0=>vec![(b-1)/2,b.saturating_sub(3),b.saturating_sub(5)],
                        // Root hub with periodic secondary hubs.
                        1=>vec![0,((b-1)/23)*23,b.saturating_sub(23)],
                        // Binary-index lattice (clear set bits).
                        2=>{let mut v=Vec::new();let mut bits=b;while bits!=0{let bit=bits & bits.wrapping_neg();v.push(b^bit);bits^=bit;}v},
                        // Variable-width funnel with long-range cross links.
                        _=>vec![b-1,b/5,b.saturating_sub(47+(b%13))],
                    };
                    for p in parents{if p<b{a[map(p)].push(id(map(b)));}}
                }
                for row in &mut a{row.sort_unstable_by_key(|v|v.index());row.dedup();}
                let e=a.iter().map(Vec::len).sum();
                let g=CsrStorage::from_rows(n,e,n*256+64,a.iter().map(|row|row.iter().copied())).unwrap();
                let root=id(map(0));let cap=n;
                let bytes=dense_bfs_memory(n,cap).unwrap().admission_bytes;
                let expected=g.affected_dense(root,cap,bytes).unwrap();
                assert_eq!(expected.len(),r);
                let mut seen=vec![false;n];for v in &expected{assert!(!seen[v.index()]);seen[v.index()]=true;}
                for i in 0..n{assert_eq!(seen[map(i)],i<r);}
                let l=ResourceLedger::new(n*256+4096);
                let mut times:[Vec<u64>;4]=std::array::from_fn(|_|Vec::new());
                let mut routes=[Route::Inline;2];
                for i in 0..24{for j in 0..4{
                    let mode=(i+j)%4;let start=Instant::now();
                    let ns=if mode==2{
                        let _lease=l.reserve(bytes).unwrap();
                        let out=g.affected_dense(root,cap,bytes).unwrap();
                        black_box(&out);let ns=start.elapsed().as_nanos() as u64;
                        assert_eq!(out,expected);ns
                    }else{
                        let out=if mode==3{accounted_sparse(&g,root,cap,&l)}
                            else{run_policy(&g,root,cap,&l,None,if mode==0{&old}else{&new})}.unwrap();
                        black_box(out.as_slice());let ns=start.elapsed().as_nanos() as u64;
                        assert_eq!(out.as_slice(),expected.as_slice());
                        if mode<2{routes[mode]=out.route;}ns
                    };
                    assert_eq!(l.reserved(),0);
                    if i>=3{times[mode].push(ns);}
                }}
                for t in &mut times{assert_eq!(t.len(),21);t.sort_unstable();}
                let q:[u64;4]=std::array::from_fn(|i|times[i][10]);
                let best=q[2].min(q[3]);
                let regret=[q[0].saturating_sub(best),q[1].saturating_sub(best)];
                for i in 0..2{sums[i]+=u128::from(regret[i]);}
                count+=1;
                println!("{family},{n},{r},{:?},{:?},{},{},{},{},{},{}",routes[0],routes[1],q[0],q[1],q[2],q[3],regret[0],regret[1]);
            }
        }
    }
    assert_eq!(count,120);
    println!("R1_SUMMARY,count={count},old_regret_ns={},new_regret_ns={},reduction_pct={:?}",sums[0],sums[1],if sums[0]>0{Some(100.0*(1.0-sums[1] as f64/sums[0] as f64))}else{None});
}
