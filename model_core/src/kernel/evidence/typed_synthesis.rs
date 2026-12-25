//! Deterministic typed graph; semantic links never enter the dependency DAG.
use super::{identity::EvidenceIdentity,live_snapshot::{MAX_NODES,MAX_EDGES}};
use std::collections::{HashSet,VecDeque};

pub(crate) const MAX_SOURCES: usize = 1024;
pub(crate) const MAX_DIM: usize = 4096;
pub(crate) const RELATED_K: usize = 8;
pub(crate) const DEFAULT_THRESHOLD_PPM: u32 = 900_000;
const SCORE_SCALE: u64 = 1_000_000_000;

struct SemanticVector {
    node: usize,
    values: Vec<f64>,
    norm_sq: f64,
    model: String,
    version: String,
}

impl SemanticVector {
    fn new(node: usize, source: Source) -> Result<Self, &'static str> {
        let values: Vec<f64> = source.vector.chunks_exact(4)
            .map(|b| f32::from_le_bytes(b.try_into().unwrap()) as f64).collect();
        let norm_sq: f64 = values.iter().map(|v| v*v).sum();
        if !norm_sq.is_finite() || norm_sq<=0.0 { return Err("invalid vector norm"); }
        Ok(Self{node,values,norm_sq,model:source.model,version:source.version})
    }
}

/// Threshold in millionths of cosine, ranking in billionths of cosine squared.
/// Admission never divides or takes a square root. Ranking uses a bounded
/// integer binary search over the squared ratio, also without division.
fn similarity_score(a: &SemanticVector,b: &SemanticVector,tau_sq: f64) -> Option<u64> {
    if a.model!=b.model || a.version!=b.version || a.values.len()!=b.values.len() { return None; }
    let dot: f64 = a.values.iter().zip(&b.values).map(|(u,v)|u*v).sum();
    let numerator=dot*dot;
    let denominator=a.norm_sq*b.norm_sq;
    if dot<=0.0 || !numerator.is_finite() || !denominator.is_finite() ||
        denominator<=0.0 || numerator<tau_sq*denominator { return None; }
    let scaled=numerator*SCORE_SCALE as f64;
    let mut lo=0u64;
    let mut hi=SCORE_SCALE;
    while lo<hi {
        let mid=lo+(hi-lo+1)/2;
        if scaled>=mid as f64*denominator { lo=mid; } else { hi=mid-1; }
    }
    Some(lo)
}

fn related_links(graph: &mut TypedGraph, vectors: &[SemanticVector], threshold_ppm: u32)
    -> Result<(), &'static str> {
    if !(1..=1_000_000).contains(&threshold_ppm) { return Err("invalid cosine threshold"); }
    let tau=threshold_ppm as f64*0.000001;
    let tau_sq=tau*tau;
    // Directed top-K: incoming degree is not capped. Each unordered pair
    // is evaluated once; only K candidates per source are retained.
    let mut best: Vec<Vec<(u64,usize)>>=vec![Vec::new();vectors.len()];
    let offer=|list: &mut Vec<(u64,usize)>,score:u64,target:usize| {
        list.push((score,target));
        list.sort_unstable_by(|a,b| b.0.cmp(&a.0).then_with(||
            graph.nodes[vectors[a.1].node].id.as_bytes().cmp(graph.nodes[vectors[b.1].node].id.as_bytes())));
        list.truncate(RELATED_K);
    };
    for i in 0..vectors.len() {
        for j in i+1..vectors.len() {
            if let Some(score)=similarity_score(&vectors[i],&vectors[j],tau_sq) {
                offer(&mut best[i],score,j);
                offer(&mut best[j],score,i);
            }
        }
    }
    let count: usize=best.iter().map(Vec::len).sum();
    if count>MAX_EDGES-graph.computational.len()-graph.semantic.len() { return Err("related edge budget"); }
    for (i,neighbors) in best.into_iter().enumerate() {
        for (_,j) in neighbors { graph.edge(vectors[i].node,vectors[j].node,Relation::RelatedTo)?; }
    }
    Ok(())
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Kind { Book, Chunk, Evidence, Claim }
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub(crate) enum Relation { DerivedFrom, Supports, RelatedTo }
#[derive(Debug)]
pub(crate) struct Node { pub id: EvidenceIdentity, pub kind: Kind }
#[derive(Debug,PartialEq,Eq,Hash,Clone,Copy)]
pub(crate) struct Edge { pub from: usize, pub to: usize, pub kind: Relation }
#[derive(Debug)]
pub(crate) struct TypedGraph {
    pub nodes: Vec<Node>,
    pub computational: Vec<Edge>,
    pub semantic: Vec<Edge>,
}
pub(crate) struct Source {
    pub chunk: String,
    pub digest: String,
    pub vector: Vec<u8>,
    pub dim: usize,
    pub model: String,
    pub version: String,
    pub exact_answer: bool,
}
fn hex_digest(s: &str) -> bool { s.len()==64 && s.bytes().all(|b| b.is_ascii_hexdigit()) }
fn valid_vector(s: &Source) -> bool {
    s.dim>0 && s.dim<=MAX_DIM && s.vector.len()==s.dim*4 &&
    !s.model.is_empty() && s.model.len()<=512 && !s.version.is_empty() && s.version.len()<=256 &&
    s.vector.chunks_exact(4).all(|b| f32::from_le_bytes(b.try_into().unwrap()).is_finite()) &&
    s.vector.chunks_exact(4).any(|b| f32::from_le_bytes(b.try_into().unwrap())!=0.0)
}
impl TypedGraph {
    fn node(&mut self, id: EvidenceIdentity, kind: Kind) -> Result<usize,&'static str> {
        if self.nodes.len()>=MAX_NODES { return Err("typed node budget"); }
        let i=self.nodes.len(); self.nodes.push(Node{id,kind}); Ok(i)
    }
    fn edge(&mut self, from: usize,to: usize,kind: Relation) -> Result<(), &'static str> {
        if self.computational.len()+self.semantic.len()>=MAX_EDGES { return Err("typed edge budget"); }
        let e=Edge{from,to,kind};
        if kind==Relation::DerivedFrom { self.computational.push(e); } else { self.semantic.push(e); }
        Ok(())
    }
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if self.nodes.len()>MAX_NODES || self.computational.len().checked_add(self.semantic.len()).ok_or("edge overflow")?>MAX_EDGES {
            return Err("typed graph bounds");
        }
        let mut ids=HashSet::new();
        if self.nodes.iter().any(|n| !ids.insert(n.id)) { return Err("duplicate typed identity"); }
        let mut seen=HashSet::new();
        let mut related_degree=vec![0usize;self.nodes.len()];
        let mut outgoing=vec![Vec::new();self.nodes.len()];
        let mut degree=vec![0usize;self.nodes.len()];
        for (edges, computational) in [(&self.computational,true),(&self.semantic,false)] {
            for e in edges {
                if e.from>=self.nodes.len() || e.to>=self.nodes.len() || e.from==e.to ||
                    (e.kind==Relation::DerivedFrom)!=computational || !seen.insert(*e) { return Err("invalid typed edge"); }
                let pair=(self.nodes[e.from].kind,self.nodes[e.to].kind);
                match e.kind {
                    Relation::DerivedFrom => {
                        if !matches!(pair,(Kind::Chunk,Kind::Book)|(Kind::Evidence,Kind::Chunk)|(Kind::Claim,Kind::Evidence)) {
                            return Err("invalid dependency types");
                        }
                        outgoing[e.from].push(e.to); degree[e.to]+=1;
                    }
                    Relation::Supports if pair==(Kind::Evidence,Kind::Claim) => {},
                    Relation::RelatedTo if pair==(Kind::Evidence,Kind::Evidence) => {
                        related_degree[e.from]+=1;
                        if related_degree[e.from]>RELATED_K { return Err("related degree bounds"); }
                    },
                    _ => return Err("invalid semantic types"),
                }
            }
        }
        check_dag(&outgoing,degree)
    }
}
fn check_dag(outgoing: &[Vec<usize>],mut degree: Vec<usize>) -> Result<(), &'static str> {
    let mut queue: VecDeque<_>=degree.iter().enumerate().filter_map(|(i,d)| (*d==0).then_some(i)).collect();
    let mut count=0;
    while let Some(i)=queue.pop_front() {
        count+=1;
        for &j in &outgoing[i] { degree[j]-=1; if degree[j]==0 { queue.push_back(j); } }
    }
    if count!=degree.len() { Err("computational cycle") } else { Ok(()) }
}
/// Only exact approved answer/chunk equality licenses Supports.
/// Cosine neighbors are semantic candidates, never entailment.
pub(crate) fn synthesize(book: &str,book_digest: &str,approval: &str,answer_digest: &str,sources: Vec<Source>)
    -> Result<TypedGraph,&'static str> {
    synthesize_with_threshold(book,book_digest,approval,answer_digest,sources,DEFAULT_THRESHOLD_PPM)
}

pub(crate) fn synthesize_with_threshold(book: &str,book_digest: &str,approval: &str,answer_digest: &str,mut sources: Vec<Source>,threshold_ppm:u32)
    -> Result<TypedGraph,&'static str> {
    if !(1..=1_000_000).contains(&threshold_ppm) { return Err("invalid cosine threshold"); }
    if book.is_empty() || book.len()>36 || approval.is_empty() || approval.len()>36 ||
        !hex_digest(book_digest) || !hex_digest(answer_digest) || sources.is_empty() || sources.len()>MAX_SOURCES {
        return Err("invalid typed source bounds");
    }
    sources.sort_by(|a,b| a.chunk.cmp(&b.chunk));
    let mut graph=TypedGraph{nodes:Vec::new(),computational:Vec::new(),semantic:Vec::new()};
    let root=graph.node(EvidenceIdentity::derive("typed-book-v1",book,book_digest),Kind::Book)?;
    let mut vectors=Vec::with_capacity(sources.len());
    let mut chunks=HashSet::new();
    let mut supports=Vec::new();
    for s in sources {
        if s.chunk.is_empty() || s.chunk.len()>36 || !hex_digest(&s.digest) || !valid_vector(&s) || !chunks.insert(s.chunk.clone()) {
            return Err("invalid typed chunk/vector");
        }
        let chunk_id=EvidenceIdentity::derive(book,&s.chunk,&s.digest);
        let chunk=graph.node(chunk_id,Kind::Chunk)?;
        graph.edge(chunk,root,Relation::DerivedFrom)?;
        let vector_hex: String=s.vector.iter().map(|b| format!("{:02x}",b)).collect();
        let vector_id=EvidenceIdentity::derive(&s.model,&s.version,&vector_hex);
        let evidence=graph.node(EvidenceIdentity::derive("typed-evidence-v1",&chunk_id.to_hex(),&vector_id.to_hex()),Kind::Evidence)?;
        graph.edge(evidence,chunk,Relation::DerivedFrom)?;
        if s.exact_answer && s.digest.eq_ignore_ascii_case(answer_digest) { supports.push(evidence); }
        vectors.push(SemanticVector::new(evidence,s)?);
    }
    if supports.is_empty() { return Err("no exact approved claim evidence"); }
    let claim=graph.node(EvidenceIdentity::derive("typed-claim-v1",book,&format!("{}:{}",approval,answer_digest)),Kind::Claim)?;
    for e in supports {
        graph.edge(claim,e,Relation::DerivedFrom)?;
        graph.edge(e,claim,Relation::Supports)?;
    }
    related_links(&mut graph,&vectors,threshold_ppm)?;
    graph.validate()?;
    Ok(graph)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source(id:&str,exact:bool)->Source {
        Source{chunk:id.into(),digest:"a".repeat(64),vector:1f32.to_le_bytes().to_vec(),dim:1,model:"m".into(),version:"1".into(),exact_answer:exact}
    }
    #[test]
    fn typed_nodes_and_semantic_separation() {
        let g=synthesize("b",&"b".repeat(64),"a",&"a".repeat(64),vec![source("2",false),source("1",true)]).unwrap();
        let h=synthesize("b",&"b".repeat(64),"a",&"a".repeat(64),vec![source("1",true),source("2",false)]).unwrap();
        assert_eq!(g.nodes.iter().map(|n|n.id).collect::<Vec<_>>(),h.nodes.iter().map(|n|n.id).collect::<Vec<_>>());
        assert_eq!(g.nodes.iter().filter(|n|n.kind==Kind::Evidence).count(),2);
        assert_eq!(g.nodes.iter().filter(|n|n.kind==Kind::Claim).count(),1);
        assert_eq!(g.semantic.iter().filter(|e|e.kind==Relation::Supports).count(),1);
        assert_eq!(g.semantic.iter().filter(|e|e.kind==Relation::RelatedTo).count(),2);
        assert!(g.computational.iter().all(|e|e.kind==Relation::DerivedFrom));
        assert!(g.validate().is_ok());
    }
    #[test]
    fn computational_cycle_rejected() {
        assert!(check_dag(&[vec![1],vec![0]],vec![1,1]).is_err());
        assert!(check_dag(&[vec![1],vec![]],vec![0,1]).is_ok());
        let mut g=synthesize("b",&"b".repeat(64),"a",&"a".repeat(64),vec![source("1",true)]).unwrap();
        g.computational.push(Edge{from:0,to:1,kind:Relation::DerivedFrom});
        assert!(g.validate().is_err());
    }
    #[test]
    fn unsupported_claim_and_invalid_vector_rejected() {
        assert!(synthesize("b",&"b".repeat(64),"a",&"a".repeat(64),vec![source("1",false)]).is_err());
        let mut s=source("1",true); s.vector=f32::NAN.to_le_bytes().to_vec();
        assert!(synthesize("b",&"b".repeat(64),"a",&"a".repeat(64),vec![s]).is_err());
        assert!(synthesize("b",&"b".repeat(64),"a",&"a".repeat(64),(0..=MAX_SOURCES).map(|i|source(&i.to_string(),true)).collect()).is_err());
    }
}

#[cfg(test)]
mod cosine_tests {
    use super::*;
    fn source(id:usize, values:&[f32], model:&str, version:&str)->Source {
        Source{chunk:id.to_string(),digest:"a".repeat(64),vector:values.iter().flat_map(|v|v.to_le_bytes()).collect(),
            dim:values.len(),model:model.into(),version:version.into(),exact_answer:id==0}
    }
    fn build(sources:Vec<Source>,threshold:u32)->TypedGraph {
        synthesize_with_threshold("b",&"b".repeat(64),"a",&"a".repeat(64),sources,threshold).unwrap()
    }
    #[test]
    fn continuous_cosine_and_threshold() {
        let a=SemanticVector::new(0,source(0,&[1.,0.],"m","1")).unwrap();
        let b=SemanticVector::new(1,source(1,&[4.,1.],"m","1")).unwrap();
        let c=SemanticVector::new(2,source(2,&[4.,3.],"m","1")).unwrap();
        let opposite=SemanticVector::new(3,source(3,&[-1.,0.],"m","1")).unwrap();
        assert_eq!(a.norm_sq,1.);
        assert_eq!(b.norm_sq,17.);
        assert_eq!(similarity_score(&a,&b,0.81),Some(941176470));
        assert_eq!(similarity_score(&a,&c,0.81),None);
        assert_eq!(similarity_score(&a,&c,0.49),Some(640000000));
        assert_eq!(similarity_score(&a,&opposite,0.01),None);
        assert!(SemanticVector::new(0,source(0,&[0.,0.],"m","1")).is_err());
        assert!(SemanticVector::new(0,source(0,&[f32::INFINITY],"m","1")).is_err());
    }
    #[test]
    fn top_k_and_identity_tie_break() {
        let g=build((0..12).map(|i|source(i,&[1.,2.],"m","1")).collect(),DEFAULT_THRESHOLD_PPM);
        let h=build((0..12).rev().map(|i|source(i,&[1.,2.],"m","1")).collect(),DEFAULT_THRESHOLD_PPM);
        assert_eq!(g.semantic,h.semantic);
        let evidence:Vec<_>=g.nodes.iter().enumerate().filter(|(_,n)|n.kind==Kind::Evidence).map(|(i,_)|i).collect();
        assert_eq!(g.semantic.iter().filter(|e|e.kind==Relation::RelatedTo).count(),12*RELATED_K);
        for &i in &evidence {
            let mut expected:Vec<_>=evidence.iter().copied().filter(|j|*j!=i).collect();
            expected.sort_by(|a,b|g.nodes[*a].id.as_bytes().cmp(g.nodes[*b].id.as_bytes()));
            expected.truncate(RELATED_K);
            let actual:Vec<_>=g.semantic.iter().filter(|e|e.kind==Relation::RelatedTo && e.from==i).map(|e|e.to).collect();
            assert_eq!(actual,expected);
        }
        assert!(g.validate().is_ok());
    }
    #[test]
    fn incompatible_vectors_and_dag_isolation() {
        let sources=||vec![source(0,&[1.,0.],"m","1"),source(1,&[4.,1.],"m","1"),
            source(2,&[1.,0.],"other","1"),source(3,&[1.,0.],"m","2"),source(4,&[1.],"m","1")];
        let g=build(sources(),900000);
        let h=build(sources(),990000);
        assert_eq!(g.computational,h.computational);
        assert_eq!(g.semantic.iter().filter(|e|e.kind==Relation::RelatedTo).count(),2);
        assert_eq!(h.semantic.iter().filter(|e|e.kind==Relation::RelatedTo).count(),0);
        assert!(g.validate().is_ok()); // reciprocal semantic edges are not a DAG cycle
        let mut invalid=g;
        let edge=*invalid.semantic.iter().find(|e|e.kind==Relation::RelatedTo).unwrap();
        invalid.computational.push(edge);
        assert!(invalid.validate().is_err());
        assert!(synthesize_with_threshold("b",&"b".repeat(64),"a",&"a".repeat(64),sources(),1000001).is_err());
    }
}
