//! F.6.2 only: independent synthetic topology evaluation, no fitting on evaluation data.
use super::{csr_storage::CsrStorage,numeric_graph::SharedGraph,native_registry::NativeRegistry,interning::NodeId,
 graph_features::{GraphFeatures,Operation,extract},execution_cost::{Engine,Coefficients,estimate},
 calibrated_selector::{Profile,CalibratedCandidate,select_calibrated},calibration_domain::CalibrationDomain,
 execution_selector::Selection,selection_evaluation::{Measurement,Evaluation,evaluate,Outcome}};
use std::{num::NonZeroU64,time::Instant,hint::black_box};
const ENGINES:[Engine;3]=[Engine::Mutable,Engine::Sparse,Engine::Dense];
const COEFF:[[u64;4];3]=[[233,0,36,23],[151,0,49,15],[214,0,3,2]];
const BELOW:[u64;3]=[69,0,17];
const ABOVE:[u64;3]=[600493,196312,12348];
fn coeff(i:usize)->Coefficients{
    let [a,b,c,d]=COEFF[i];
    Coefficients{base_ns:a,per_graph_node_ns:b,per_visited_node_ns:c,per_scanned_edge_ns:d}
}
fn id(i:usize)->NodeId{NodeId::from_index(i).unwrap()}
fn training()->([Profile;3],CalibrationDomain){
    let mut rows:[Vec<(GraphFeatures,u64)>;3]=std::array::from_fn(|_|Vec::new());
    for line in include_str!("bench047_train_p50.csv").lines().skip(1){
        let p:Vec<_>=line.split(',').collect();
        let n=|i:usize|p[i].parse::<usize>().unwrap();
        let f=GraphFeatures{nodes:n(0),edges:n(1),root_degree:n(4),visit_cap:n(5),operation:Operation::Affected};
        for i in 0..3{rows[i].push((f,p[8+i].parse().unwrap()));}
    }
    let mut domain=CalibrationDomain::new(&rows[0][0].0).unwrap();
    let profiles=std::array::from_fn(|i|{
        assert_eq!(rows[i].len(),27);
        let mut lo=0;let mut hi=0;
        for (f,t) in &rows[i]{
            domain.observe(f).unwrap();
            let s=estimate(f,ENGINES[i],coeff(i)).unwrap();
            lo=lo.max(s.low_ns.saturating_sub(*t));hi=hi.max(t.saturating_sub(s.high_ns));
        }
        assert_eq!((lo,hi),(BELOW[i],ABOVE[i]));
        Profile::fit(ENGINES[i],coeff(i),&rows[i]).unwrap()
    });
    (profiles,domain)
}
// Fresh topology families; every edge points forward.
fn adjacency(n:usize,shape:usize)->Vec<Vec<usize>>{
    let mut a=vec![Vec::new();n];
    for b in 1..n{
        let parents=match shape{
            // Serial diamonds: split and reconverge every three vertices.
            0=>match b%3{1=>vec![b-1],2=>vec![b-2],_=>vec![b-2,b-1]},
            // Comb: even-index spine with a private tooth at each spine node.
            1=>if b%2==0{vec![b-2]}else{vec![b-1]},
            // Alternating two-wide complete bipartite layers.
            2=>if b<2{vec![]}else{vec![2*(b/2-1),2*(b/2-1)+1]},
            // Long-range skip DAG: chain plus a fixed stride, not local layered DAG.
            _=>if b>=17{vec![b-1,b-17]}else{vec![b-1]},
        };
        for p in parents{a[p].push(b);}
    }
    a
}
fn ablation(f:&GraphFeatures,domain:&CalibrationDomain,policy:usize)->Selection{
    if !domain.contains(f).unwrap(){return Selection::Uncertain;}
    let bounds:[(u64,u64);3]=std::array::from_fn(|i|{
        let s=estimate(f,ENGINES[i],coeff(i)).unwrap();
        let lo=if policy==2{0}else{BELOW[i]};
        let hi=if policy==2 || (policy==1 && i==0){0}else{ABOVE[i]};
        (s.low_ns.saturating_sub(lo),s.high_ns.checked_add(hi).unwrap())
    });
    for i in 0..3{
        if (0..3).all(|j|i==j || bounds[i].1<bounds[j].0){return Selection::Preferred(ENGINES[i]);}
    }
    Selection::Uncertain
}
#[test]
#[ignore]
fn benchmark_independent_calibration(){
    let (profiles,domain)=training();
    let candidates=std::array::from_fn(|i|CalibratedCandidate{engine:ENGINES[i],eligible:true,profile:Some(&profiles[i])});
    let mut totals:[Evaluation;3]=std::array::from_fn(|_|Evaluation::default());
    let mut interval_hits=[0usize;3];let mut in_domain=0usize;let mut scenarios=0usize;
    println!("scenario,shape,nodes,edges,root,degree,cap,reached,in_domain,mutable_p50,sparse_p50,dense_p50,mutable_p95,sparse_p95,dense_p95,full,mutable_ablation,no_envelope");
    for n in [512usize,1024,8192,32768,65536]{
        for (shape,name) in ["diamond","comb","bipartite","skip17"].into_iter().enumerate(){
            let a=adjacency(n,shape);
            let mut graph=SharedGraph::<NativeRegistry>::new(n,n*4,n*8);
            for i in 0..n{graph.register(&NonZeroU64::new(u64::MAX-i as u64).unwrap()).unwrap();}
            for (p,children) in a.iter().enumerate(){for &b in children{graph.connect_resolved(id(p),id(b)).unwrap();}}
            graph.validate().unwrap();
            let budget=n*64+64;
            let csr=CsrStorage::from_graph(&graph,budget).unwrap();
            for root in [0,n/4,n/2,n-1]{
                let f=extract(&csr,id(root),n,Operation::Affected).unwrap();
                // Independent reference closure: forward topological scan of original adjacency.
                let mut seen=vec![false;n];seen[root]=true;
                for p in root..n{if seen[p]{for &b in &a[p]{seen[b]=true;}}}
                let reached=seen.iter().filter(|&&v|v).count();
                let expected:std::collections::HashSet<_>=seen.iter().enumerate().filter_map(|(i,&v)|v.then(||id(i))).collect();
                let inside=domain.contains(&f).unwrap();
                let full=select_calibrated(&f,&candidates).unwrap();
                assert_eq!(full,ablation(&f,&domain,0));
                let decisions=[full,ablation(&f,&domain,1),ablation(&f,&domain,2)];
                let mut times:[Vec<u64>;3]=std::array::from_fn(|_|Vec::new());
                for i in 0..24{
                    for j in 0..3{
                        let mode=(i+j)%3;
                        let start=Instant::now();
                        let result:Vec<NodeId>=match mode{
                            0=>graph.benchmark_affected_ids(id(root)).into_iter().collect(),
                            1=>csr.affected_sparse(id(root),n).unwrap(),
                            _=>csr.affected_dense(id(root),n,budget).unwrap(),
                        };
                        black_box(&result);
                        let ns=u64::try_from(start.elapsed().as_nanos()).unwrap();
                        assert_eq!(result.len(),reached);
                        assert_eq!(result.iter().copied().collect::<std::collections::HashSet<_>>(),expected);
                        if i>=3{assert!(ns>0);times[mode].push(ns);}
                    }
                }
                for t in &mut times{t.sort_unstable();}
                let p50:[u64;3]=std::array::from_fn(|i|times[i][10]);
                let p95:[u64;3]=std::array::from_fn(|i|times[i][19]);
                let measurements=std::array::from_fn(|i|Measurement{engine:ENGINES[i],eligible:true,p50_ns:Some(p50[i])});
                println!("scenario,{name},{n},{},{root},{},{},{reached},{inside},{},{},{},{},{},{},{:?},{:?},{:?}",f.edges,f.root_degree,f.visit_cap,p50[0],p50[1],p50[2],p95[0],p95[1],p95[2],decisions[0],decisions[1],decisions[2]);
                for (i,d) in decisions.into_iter().enumerate(){
                    let o=evaluate(&f,d,&measurements).unwrap();
                    if let Outcome::Selected{best_ns,selected_ns,regret_ns}=&o{
                        println!("regret,{name},{n},{root},{i},{best_ns},{selected_ns},{regret_ns}");
                    }
                    totals[i].observe(o).unwrap();
                }
                if inside{
                    in_domain+=1;
                    for i in 0..3{
                        let s=estimate(&f,ENGINES[i],coeff(i)).unwrap();
                        if s.low_ns.saturating_sub(BELOW[i])<=p50[i] && p50[i]<=s.high_ns.checked_add(ABOVE[i]).unwrap(){interval_hits[i]+=1;}
                    }
                }
                scenarios+=1;
            }
        }
    }
    assert_eq!(scenarios,80);
    println!("domain,{in_domain},{scenarios},interval_hits={interval_hits:?}");
    for (i,t) in totals.iter().enumerate(){
        println!("summary,{i},coverage={:?},selected={},uncertain={},optimal={},sum_regret_ns={},max_regret_ns={}",t.coverage(),t.selected,t.uncertain,t.optimal,t.regret_sum_ns,t.max_regret_ns);
    }
}
