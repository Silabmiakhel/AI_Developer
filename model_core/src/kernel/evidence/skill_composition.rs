
 //! Bounded forward composition and exploratory cross-book links.
use super::{identity::EvidenceIdentity,skill_synthesis::DistilledSkill,typed_synthesis::{TypedGraph,Kind,Relation,ClaimStatus,MAX_SOURCES}};
use std::collections::{HashMap,HashSet};
const MAX_DEPTH:usize=8;
const PPM:u64=1_000_000;
#[derive(Debug,PartialEq,Eq)]
pub(crate) struct ComposedCapability {
    pub capability_id:EvidenceIdentity,pub target_claim:EvidenceIdentity,
    pub ordered_skill_ids:Vec<EvidenceIdentity>,pub initial_premises:Vec<EvidenceIdentity>,
    pub chain_depth:usize,pub composed_confidence_ppm:u32,
}
#[derive(Debug,PartialEq,Eq)]
pub(crate) struct CrossBookDiscovery {
    pub discovery_id:EvidenceIdentity,pub book_a:String,pub book_b:String,
    pub evidence_a:EvidenceIdentity,pub evidence_b:EvidenceIdentity,
    pub claim_a:EvidenceIdentity,pub claim_b:EvidenceIdentity,
    pub similarity_billionths:u64,pub discovery_score_ppm:u32,
}
fn sort(ids:&mut [EvidenceIdentity]) {ids.sort_unstable_by(|a,b|a.as_bytes().cmp(b.as_bytes()));}
pub(crate) fn compose_skills_forward(skills:&[DistilledSkill],available_claims:&[EvidenceIdentity],blocked_claims:&[EvidenceIdentity])->Result<Vec<ComposedCapability>,&'static str>{
    if skills.len()>MAX_SOURCES || available_claims.len()>MAX_SOURCES || blocked_claims.len()>MAX_SOURCES {return Err("composition budget");}
    let blocked:HashSet<_>=blocked_claims.iter().copied().collect();
    let initial:HashSet<_>=available_claims.iter().copied().filter(|x|!blocked.contains(x)).collect();
    let mut ids=HashSet::new();
    let mut targets=HashSet::new();
    for s in skills {
        if !ids.insert(s.skill_id)||!targets.insert(s.target_claim)||s.required_premises.is_empty()||s.required_premises.len()>MAX_SOURCES||s.skill_confidence_ppm>PPM as u32||s.min_supporting_books==0 {return Err("invalid skill");}
        let unique:HashSet<_>=s.required_premises.iter().collect();
        if unique.len()!=s.required_premises.len() {return Err("duplicate skill premise");}
    }
    let mut ordered:Vec<_>=skills.iter().collect();
    ordered.sort_unstable_by(|a,b|a.skill_id.as_bytes().cmp(b.skill_id.as_bytes()));
    // Synchronous rounds: a target may only depend on claims available in
    // earlier rounds. Each target is produced once; no cyclic proof is emitted.
    let mut known:HashMap<EvidenceIdentity,(usize,Vec<usize>,Vec<EvidenceIdentity>)>=initial.iter().map(|&x|(x,(0,vec![],vec![x]))).collect();
    let mut out=Vec::new();
    for depth in 1..=MAX_DEPTH {
        let mut next=Vec::new();
        for (i,s) in ordered.iter().enumerate() {
            if known.contains_key(&s.target_claim)||blocked.contains(&s.target_claim)||s.required_premises.iter().any(|x|blocked.contains(x)||!known.contains_key(x)) {continue;}
            let mut steps=HashSet::new(); let mut roots=HashSet::new();
            for x in &s.required_premises {
                let (_,a,b)=&known[x]; steps.extend(a.iter().copied()); roots.extend(b.iter().copied());
            }
            // Keep topological order using production round, then canonical ID.
            let mut steps:Vec<_>=steps.into_iter().collect();
            steps.sort_unstable_by_key(|&j|(known[&ordered[j].target_claim].0,j));
            steps.push(i);
            // Bound total rule firings as well as longest path.
            if steps.len()>MAX_DEPTH {continue;}
            let mut roots:Vec<_>=roots.into_iter().collect();sort(&mut roots);
            let mut score=PPM;
            let mut skill_ids=Vec::new();
            for &j in &steps {score=score*ordered[j].skill_confidence_ppm as u64/PPM;skill_ids.push(ordered[j].skill_id);}
            score=score*8/(7+depth as u64);
            let mut encoded=format!("{}:",skill_ids.len());
            for id in &skill_ids {encoded.push_str(&id.to_hex());}
            encoded.push_str(&format!("{}:",roots.len()));
            for id in &roots {encoded.push_str(&id.to_hex());}
            out.push(ComposedCapability{capability_id:EvidenceIdentity::derive("composed-capability-v1",&s.target_claim.to_hex(),&encoded),target_claim:s.target_claim,ordered_skill_ids:skill_ids,initial_premises:roots.clone(),chain_depth:depth,composed_confidence_ppm:score as u32});
            next.push((s.target_claim,(depth,steps,roots)));
        }
        if next.is_empty(){break;}
        known.extend(next);
    }
    out.sort_unstable_by(|a,b|b.composed_confidence_ppm.cmp(&a.composed_confidence_ppm).then_with(||a.capability_id.as_bytes().cmp(b.capability_id.as_bytes())));
    Ok(out)
}
pub(crate) fn discover_cross_book_bridges(graph:&TypedGraph,max_results:usize)->Result<Vec<CrossBookDiscovery>,&'static str>{
    if max_results>MAX_SOURCES {return Err("discovery result budget");}
    graph.validate()?;
    let n=graph.nodes.len();
    let mut parent=vec![None;n];let mut owner=vec![None;n];
    let mut conflicts=HashSet::new();
    for e in &graph.computational {if matches!(graph.nodes[e.from].kind,Kind::Chunk|Kind::Evidence){parent[e.from]=Some(e.to);}}
    for e in &graph.semantic {
        match e.kind {Relation::Supports=>owner[e.from]=Some(e.to),Relation::Contradicts=>{conflicts.insert((e.from.min(e.to),e.from.max(e.to)));},_=>{}}
    }
    let reports=graph.analyze_reasoning_chains()?;
    let healthy:HashSet<_>=reports.iter().filter(|r|r.status==ClaimStatus::Uncontested).map(|r|r.step.claim_id).collect();
    let support:HashMap<_,_>=graph.analyze_claims().into_iter().map(|r|(r.claim_id,r.supporting_books)).collect();
    let mut seen=HashSet::new();let mut out=Vec::new();
    for e in &graph.semantic {
        if e.kind!=Relation::RelatedTo {continue;}
        let (a,b)=if graph.nodes[e.from].id.as_bytes()<graph.nodes[e.to].id.as_bytes(){(e.from,e.to)}else{(e.to,e.from)};
        if !seen.insert((a,b)){continue;}
        let (Some(ba),Some(bb),Some(ca),Some(cb))=(parent[a].and_then(|x|parent[x]),parent[b].and_then(|x|parent[x]),owner[a],owner[b]) else {continue;};
        if ba==bb||ca==cb||conflicts.contains(&(a.min(b),a.max(b)))||conflicts.contains(&(ca.min(cb),ca.max(cb))) {continue;}
        let (claim_a,claim_b)=(graph.nodes[ca].id,graph.nodes[cb].id);
        if !healthy.contains(&claim_a)||!healthy.contains(&claim_b){continue;}
        let rank=*graph.related_ranks.get(&(e.from,e.to)).ok_or("missing related rank")?;
        if rank>1_000_000_000 {return Err("invalid related rank");}
        if let Some(reverse)=graph.related_ranks.get(&(e.to,e.from)){if *reverse!=rank{return Err("inconsistent related rank");}}
        let book_a=graph.book_labels.get(&ba).ok_or("missing book label")?.clone();
        let book_b=graph.book_labels.get(&bb).ok_or("missing book label")?.clone();
        if book_a.eq_ignore_ascii_case(&book_b){continue;}
        let count=(*support.get(&claim_a).unwrap_or(&0)).min(*support.get(&claim_b).unwrap_or(&0)).min(MAX_SOURCES) as u64;
        let score=rank*count/(1000*(count+1));
        let (evidence_a,evidence_b)=(graph.nodes[a].id,graph.nodes[b].id);
        out.push(CrossBookDiscovery{discovery_id:EvidenceIdentity::derive("cross-book-discovery-v1",&evidence_a.to_hex(),&evidence_b.to_hex()),book_a,book_b,evidence_a,evidence_b,claim_a,claim_b,similarity_billionths:rank,discovery_score_ppm:score as u32});
    }
    out.sort_unstable_by(|a,b|b.discovery_score_ppm.cmp(&a.discovery_score_ppm).then_with(||a.discovery_id.as_bytes().cmp(b.discovery_id.as_bytes())));
    out.truncate(max_results);Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    use super::super::typed_synthesis::{ApprovedBook,Source,synthesize_multi_book_with_threshold};
    fn id(n:usize)->EvidenceIdentity{EvidenceIdentity::derive("test","claim",&n.to_string())}
    fn skill(a:usize,b:usize)->DistilledSkill{DistilledSkill{skill_id:id(a+100),target_claim:id(a),required_premises:vec![id(b)],supporting_experiences:vec![id(a+200)],skill_confidence_ppm:800000,min_supporting_books:1,depth:1}}
    #[test]
    fn composition_three_steps(){
        let s=[skill(3,2),skill(1,0),skill(2,1)];
        let r=compose_skills_forward(&s,&[id(0)],&[]).unwrap();
        assert_eq!(r.len(),3);assert_eq!(r[0].composed_confidence_ppm,800000);
        assert_eq!(r[2].chain_depth,3);assert_eq!(r[2].composed_confidence_ppm,409600);
        assert_eq!(r[2].initial_premises,vec![id(0)]);
    }
    #[test]
    fn composition_blocks_and_cycles(){
        assert!(compose_skills_forward(&[skill(1,0),skill(2,1)],&[id(0)],&[id(1)]).unwrap().is_empty());
        assert!(compose_skills_forward(&[skill(1,2),skill(2,1)],&[],&[]).unwrap().is_empty());
    }
    #[test]
    fn cross_book_unique_bridge(){
        let books=(0..2).map(|i|{let digest=format!("{:064x}",i);ApprovedBook{book:format!("b{}",i),book_digest:"b".repeat(64),approval:format!("a{}",i),answer_digest:digest.clone(),sources:vec![Source{chunk:"c".into(),digest,vector:1f32.to_le_bytes().to_vec(),dim:1,model:"m".into(),version:"1".into(),exact_answer:true}]}}).collect();
        let g=synthesize_multi_book_with_threshold(books,900000,&[]).unwrap();
        let r=discover_cross_book_bridges(&g,10).unwrap();
        assert_eq!(r.len(),1);assert_eq!(r[0].similarity_billionths,1_000_000_000);assert_eq!(r[0].discovery_score_ppm,500000);
    }
}
