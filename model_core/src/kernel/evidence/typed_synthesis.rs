//! Deterministic typed graph; semantic links never enter the dependency DAG.
use super::{identity::EvidenceIdentity,live_snapshot::{MAX_NODES,MAX_EDGES}};
use std::collections::{HashSet,VecDeque,BTreeMap};

pub(crate) const MAX_SOURCES: usize = 1024;
pub(crate) const MAX_DIM: usize = 4096;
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
                    Relation::RelatedTo if pair==(Kind::Evidence,Kind::Evidence) => {},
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
/// Only exact approved answer/chunk equality licenses Supports. Identical
/// finite vectors of the same model/version license RelatedTo, not entailment.
pub(crate) fn synthesize(book: &str,book_digest: &str,approval: &str,answer_digest: &str,mut sources: Vec<Source>)
    -> Result<TypedGraph,&'static str> {
    if book.is_empty() || book.len()>36 || approval.is_empty() || approval.len()>36 ||
        !hex_digest(book_digest) || !hex_digest(answer_digest) || sources.is_empty() || sources.len()>MAX_SOURCES {
        return Err("invalid typed source bounds");
    }
    sources.sort_by(|a,b| a.chunk.cmp(&b.chunk));
    let mut graph=TypedGraph{nodes:Vec::new(),computational:Vec::new(),semantic:Vec::new()};
    let root=graph.node(EvidenceIdentity::derive("typed-book-v1",book,book_digest),Kind::Book)?;
    let mut previous=BTreeMap::new();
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
        if let Some(prior)=previous.insert(vector_id.to_hex(),evidence) {
            graph.edge(prior,evidence,Relation::RelatedTo)?;
        }
        if s.exact_answer && s.digest.eq_ignore_ascii_case(answer_digest) { supports.push(evidence); }
    }
    if supports.is_empty() { return Err("no exact approved claim evidence"); }
    let claim=graph.node(EvidenceIdentity::derive("typed-claim-v1",book,&format!("{}:{}",approval,answer_digest)),Kind::Claim)?;
    for e in supports {
        graph.edge(claim,e,Relation::DerivedFrom)?;
        graph.edge(e,claim,Relation::Supports)?;
    }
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
        assert_eq!(g.semantic.iter().filter(|e|e.kind==Relation::RelatedTo).count(),1);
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
