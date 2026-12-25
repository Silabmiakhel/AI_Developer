//! BENCH-UEGDI-047 training-only replay. No runtime fitting or external dependencies.
use super::{calibrated_selector::Profile,execution_cost::{Engine,Coefficients,estimate},graph_features::{GraphFeatures,Operation},residual_calibration::ResidualEnvelope};
const DATA:&str=include_str!("bench047_train_p50.csv");
const SEEDS:[[i128;4];3]=[[212,0,35,23],[151,0,49,15],[183,0,3,2]];
struct Row{f:GraphFeatures,x:[i128;4],t:[u64;3]}
fn rows()->Result<Vec<Row>,&'static str>{
    let mut out=Vec::new();
    let mut keys=std::collections::BTreeSet::new();
    for line in DATA.lines().skip(1){
        let p:Vec<_>=line.split(',').collect();
        if p.len()!=11{return Err("invalid row");}
        let n=|i:usize|p[i].parse::<usize>().map_err(|_|"invalid integer");
        let nodes=n(0)?;let edges=n(1)?;let root=n(3)?;
        let degree=n(4)?;let cap=n(5)?;let reached=n(6)?;let scanned=n(7)?;
        if ![1024,8192,32768].contains(&nodes) || !["chain","tree","layered"].contains(&p[2]) ||
            ![0,nodes/2,nodes-1].contains(&root) || !keys.insert((nodes,p[2],root)) ||
            edges>131062 || cap!=nodes || reached<=degree || reached>cap || scanned<degree || scanned>edges {
            return Err("invalid training scenario");
        }
        let f=GraphFeatures{nodes,edges,root_degree:degree,visit_cap:cap,operation:Operation::Affected};
        f.validate()?;
        let t=[n(8)? as u64,n(9)? as u64,n(10)? as u64];
        if t.iter().any(|&v|v==0 || v>1_000_000_000){return Err("invalid timing");}
        out.push(Row{f,x:[1,nodes as i128,reached as i128,scanned as i128],t});
    }
    if out.len()!=27{return Err("incomplete training set");}
    Ok(out)
}
// Exact integer coordinate minimization; ties round upward.
// Bounded inputs keep unweighted products safe; weighted sums use checked arithmetic.
fn fit_coefficients(rows:&[Row],engine:usize)->Result<[i128;4],&'static str>{
    let mut c=SEEDS[engine];
    for _ in 0..10_000{
        let old=c;
        for j in 0..4{
            let mut a=0i128;let mut b=0i128;
            for r in rows{
                let t=i128::from(r.t[engine]);
                let w=1_000_000_000/t;
                let w2=w*w;
                let other:i128=(0..4).filter(|&k|k!=j).map(|k|r.x[k]*c[k]).sum();
                let ax=w2.checked_mul(r.x[j]).ok_or("fit overflow")?;
                a=a.checked_add(ax.checked_mul(r.x[j]).ok_or("fit overflow")?).ok_or("fit overflow")?;
                b=b.checked_add(ax.checked_mul(t-other).ok_or("fit overflow")?).ok_or("fit overflow")?;
            }
            c[j]=if a==0 || b<=0{0}else{
                let q=b/a;let rem=b%a;
                q+i128::from(rem>=a-rem)
            };
            if c[j]>1_000_000_000{return Err("coefficient bound");}
        }
        if old==c{return Ok(c);}
    }
    Err("fit did not converge")
}
#[test]
fn replay_bench047_training_profiles(){
    let rows=rows().unwrap();
    for (i,engine) in [Engine::Mutable,Engine::Sparse,Engine::Dense].into_iter().enumerate(){
        let c=fit_coefficients(&rows,i).unwrap();
        let coefficients=Coefficients{base_ns:c[0] as u64,per_graph_node_ns:c[1] as u64,per_visited_node_ns:c[2] as u64,per_scanned_edge_ns:c[3] as u64};
        let samples:Vec<_>=rows.iter().map(|r|(r.f,r.t[i])).collect();
        let _profile=Profile::fit(engine,coefficients,&samples).unwrap();
        let mut envelope=ResidualEnvelope::default();
        let mut below=0;let mut above=0;
        for (f,t) in &samples{
            let s=estimate(f,engine,coefficients).unwrap();
            below=below.max(s.low_ns.saturating_sub(*t));
            above=above.max(t.saturating_sub(s.high_ns));
            envelope.observe(&s,*t).unwrap();
        }
        for (f,t) in &samples{
            let s=envelope.adjust(&estimate(f,engine,coefficients).unwrap()).unwrap();
            assert!(s.low_ns<=*t && *t<=s.high_ns);
        }
        println!("{engine:?},coefficients={c:?},below={below},above={above},samples={}",samples.len());
        assert_eq!(c,[[233,0,36,23],[151,0,49,15],[214,0,3,2]][i]);
    }
}
