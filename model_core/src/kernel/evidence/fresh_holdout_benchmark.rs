//! BENCH-UEGDI-053: frozen-policy fresh synthetic holdout, no fitting.
use super::{csr_storage::CsrStorage,interning::NodeId,micro_probe_resume as affected,
 adaptive_impact_order as impact,resource_ledger::ResourceLedger,
 workspace_accounting::{dense_bfs_memory,dense_order_memory}};
use std::{time::Instant,hint::black_box};
fn id(i:usize)->NodeId{NodeId::from_index(i).unwrap()}
const SIZES:[usize;4]=[1537,12289,49157,98317];
const REACH:[usize;7]=[1,3,11,27,35,97,0];
// New families: divisibility DAG, seeded recursive multi-parent DAG,
// asymmetric fan-out/fan-in blocks, and dense 12-node communities.
// Non-contiguous reversed IDs; background component disconnected from root.
fn fixture(n:usize,r:usize,f:usize)->(Vec<Vec<NodeId>>,NodeId){
    let mut a=vec![Vec::new();n];
    let map=|i:usize|n-1-i;
    let mut seed=0x9e3779b97f4a7c15u64 ^ n as u64 ^ ((r as u64)<<16);
    for (start,len) in [(0,r),(r,n-r)]{
        for b in 1..len{
            let mut parents=Vec::new();
            match f{
                0=>{parents.push((b+1)/2-1);if (b+1)%3==0{parents.push((b+1)/3-1);}},
                1=>{for _ in 0..3{seed=seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);parents.push((seed>>32) as usize%b);}},
                2=>{let base=(b/7)*7;if b%7==0{parents.extend(b-6..b);}else if b%7==6{parents.extend(base..b);}else{parents.push(base);}},
                _=>{let base=(b/12)*12;if b%12==0{parents.push(b-1);}else{parents.extend(base..b);}},
            }
            parents.sort_unstable();parents.dedup();
            for p in parents{a[map(start+p)].push(id(map(start+b)));}
        }
    }
    // Incoming dependency from outside the closure.
    if r<n{a[map(r)].push(id(map(r-1)));}
    for row in &mut a{row.sort_unstable_by_key(|id|id.index());row.dedup();}
    (a,id(map(0)))
}
fn closure(a:&[Vec<NodeId>],root:NodeId)->Vec<bool>{
    let mut seen=vec![false;a.len()];let mut todo=vec![root];seen[root.index()]=true;
    while let Some(v)=todo.pop(){for &c in &a[v.index()]{if !seen[c.index()]{seen[c.index()]=true;todo.push(c);}}}
    seen
}
fn validate(a:&[Vec<NodeId>],seen:&[bool],out:&[NodeId],order:bool){
    let mut rank=vec![usize::MAX;a.len()];
    for (i,&v) in out.iter().enumerate(){assert!(seen[v.index()]);assert_eq!(rank[v.index()],usize::MAX);rank[v.index()]=i;}
    for (i,&v) in seen.iter().enumerate(){assert_eq!(v,rank[i]!=usize::MAX);if v&&order{for &c in &a[i]{assert!(rank[i]<rank[c.index()]);}}}
}
#[derive(Default)]
struct Summary{total:usize,covered:usize,inline:usize,compared:usize,win:[usize;2],sum:[u128;2],max:[u64;2],ratios:[Vec<f64>;2]}
impl Summary{
    fn record(&mut self,inline:bool,adaptive:[u64;2],best:[u64;2]){
        self.covered+=1;self.inline+=usize::from(inline);self.compared+=1;
        for q in 0..2{let regret=adaptive[q].saturating_sub(best[q]);self.sum[q]+=regret as u128;self.max[q]=self.max[q].max(regret);self.win[q]+=usize::from(adaptive[q]<=best[q]);if best[q]>0{self.ratios[q].push(adaptive[q] as f64/best[q] as f64);}}
    }
    fn report(&mut self,name:&str){
        println!("summary,{name},total={},covered={},heap_free_path={},compared={},wins={:?},sum_regret_ns={:?},max_regret_ns={:?}",self.total,self.covered,self.inline,self.compared,self.win,self.sum,self.max);
        for q in 0..2{let r=&mut self.ratios[q];r.sort_by(f64::total_cmp);if !r.is_empty(){println!("ratio,{name},q={q},count={},median={},max={}",r.len(),r[r.len()/2],r[r.len()-1]);}}
    }
}
#[test]
#[ignore]
fn benchmark_f64_fresh_holdout(){
    let mut summaries:[Summary;2]=std::array::from_fn(|_|Summary::default());
    println!("scenario,operation,family,n,reached,route,adaptive_p50,adaptive_p95,dense_p50,dense_p95,sparse_p50,sparse_p95,best_p50,best_p95,regret_p50,regret_p95");
    for n in SIZES{for f in 0..4{for requested in REACH{
        let r=if requested==0{n}else{requested};
        let (a,root)=fixture(n,r,f);let seen=closure(&a,root);
        assert_eq!(seen.iter().filter(|&&v|v).count(),r);
        let e=a.iter().map(Vec::len).sum();
        let g=CsrStorage::from_rows(n,e,n*128+64,a.iter().map(|row|row.iter().copied())).unwrap();
        for op in 0..2{
            let s=&mut summaries[op];s.total+=1;
            let memory=if op==0{dense_bfs_memory(n,n)}else{dense_order_memory(n,n)}.unwrap();
            let l=ResourceLedger::new(n*128+4096);
            let expected=if op==0{g.affected_dense(root,n,memory.admission_bytes)}else{g.impact_order_dense(root,n,memory.admission_bytes)}.unwrap();
            validate(&a,&seen,&expected,op==1);
            let modes=if op==0{3}else{2};
            let mut times:[Vec<u64>;3]=std::array::from_fn(|_|Vec::new());
            let mut route=String::new();let mut inline=false;let mut failure=None;
            for i in 0..24{for j in 0..modes{
                let mode=(i+j)%modes;let start=Instant::now();
                let ns=match (op,mode){
                    (0,0)=>match affected::run(&g,root,n,&l,None){
                        Ok(o)=>{black_box(o.as_slice());let ns=start.elapsed().as_nanos() as u64;assert_eq!(o.as_slice(),expected);inline=o.route==affected::Route::Inline;route=format!("{:?}",o.route);Some(ns)},
                        Err(e)=>{failure=Some(e);None}
                    },
                    (1,0)=>match impact::adaptive(&g,root,n,&l){
                        Ok(o)=>{black_box(o.as_slice());let ns=start.elapsed().as_nanos() as u64;assert_eq!(o.as_slice(),expected);inline=o.route()!=impact::Route::Dense;route=format!("{:?}",o.route());Some(ns)},
                        Err(e)=>{failure=Some(e);None}
                    },
                    (0,2)=>{let o=affected::accounted_sparse(&g,root,n,&l).unwrap();black_box(o.as_slice());let ns=start.elapsed().as_nanos() as u64;assert_eq!(o.as_slice(),expected);Some(ns)},
                    _=>{let _lease=l.reserve(memory.admission_bytes).unwrap();
                        let o=if op==0{g.affected_dense(root,n,memory.admission_bytes)}else{g.impact_order_dense(root,n,memory.admission_bytes)}.unwrap();
                        black_box(&o);let ns=start.elapsed().as_nanos() as u64;assert_eq!(o,expected);Some(ns)}
                };
                assert_eq!(l.reserved(),0);
                if i>=3{if let Some(ns)=ns{times[mode].push(ns);}}
            }}
            if let Some(err)=failure{println!("uncovered,{op},{f},{n},{r},{err}");continue;}
            for t in &mut times[..modes]{assert_eq!(t.len(),21);t.sort_unstable();}
            let q=|m:usize|[times[m][10],times[m][19]];
            let ad=q(0);let dense=q(1);let sparse=if op==0{Some(q(2))}else{None};
            let best=if let Some(sp)=sparse{[dense[0].min(sp[0]),dense[1].min(sp[1])]}else{dense};
            let regret=[ad[0].saturating_sub(best[0]),ad[1].saturating_sub(best[1])];
            let sp=sparse.map(|v|format!("{},{}",v[0],v[1])).unwrap_or_else(||"NA,NA".into());
            println!("scenario,{op},{f},{n},{r},{route},{},{},{},{},{sp},{},{},{},{}",ad[0],ad[1],dense[0],dense[1],best[0],best[1],regret[0],regret[1]);
            s.record(inline,ad,best);
        }
    }}}
    for (s,name) in summaries.iter_mut().zip(["Affected","ImpactOrder"]){assert_eq!(s.total,112);s.report(name);}
}
