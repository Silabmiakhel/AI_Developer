//! Deterministic typed graph; semantic links never enter the dependency DAG.
use super::{identity::EvidenceIdentity,live_snapshot::{MAX_NODES,MAX_EDGES}};
use std::collections::{HashSet,VecDeque};

pub(crate) const MAX_SOURCES: usize = 1024;
pub(crate) const MAX_REASONING_DEPTH: usize = 16;
// Fixed analysis universe: exact deduplication even in diamond DAGs.
const MAX_REASONING_CLAIMS: usize = MAX_SOURCES;
const REASONING_WORDS: usize = MAX_SOURCES / 64;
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
        for (score,j) in neighbors { graph.edge(vectors[i].node,vectors[j].node,Relation::RelatedTo)?; graph.related_ranks.insert((vectors[i].node,vectors[j].node),score); }
    }
    Ok(())
}

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Kind { Book, Chunk, Evidence, Claim }
#[derive(Clone,Copy,Debug,PartialEq,Eq,Hash)]
pub(crate) enum Relation { DerivedFrom, Supports, RelatedTo, Contradicts }
#[derive(Debug)]
pub(crate) struct Node { pub id: EvidenceIdentity, pub kind: Kind }
#[derive(Debug,PartialEq,Eq,Hash,Clone,Copy)]
pub(crate) struct Edge { pub from: usize, pub to: usize, pub kind: Relation }
#[derive(Debug)]
pub(crate) struct TypedGraph {
    pub nodes: Vec<Node>,
    pub computational: Vec<Edge>,
    pub semantic: Vec<Edge>,
    pub(crate) book_labels: std::collections::HashMap<usize,String>,
    pub(crate) related_ranks: std::collections::HashMap<(usize,usize),u64>,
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
        let mut provenance=vec![false;self.nodes.len()];
        let mut supported=vec![false;self.nodes.len()];
        let mut outgoing=vec![Vec::new();self.nodes.len()];
        let mut degree=vec![0usize;self.nodes.len()];
        for (edges, computational) in [(&self.computational,true),(&self.semantic,false)] {
            for e in edges {
                if e.from>=self.nodes.len() || e.to>=self.nodes.len() || e.from==e.to ||
                    (e.kind==Relation::DerivedFrom)!=computational || !seen.insert(*e) { return Err("invalid typed edge"); }
                let pair=(self.nodes[e.from].kind,self.nodes[e.to].kind);
                match e.kind {
                    Relation::DerivedFrom => {
                        if !matches!(pair,(Kind::Chunk,Kind::Book)|(Kind::Evidence,Kind::Chunk)|(Kind::Claim,Kind::Evidence)|(Kind::Claim,Kind::Claim)) {
                            return Err("invalid dependency types");
                        }
                        if matches!(pair.0,Kind::Chunk|Kind::Evidence) {
                            if provenance[e.from] { return Err("multiple provenance parents"); }
                            provenance[e.from]=true;
                        }
                        outgoing[e.from].push(e.to); degree[e.to]+=1;
                    }
                    Relation::Supports if pair==(Kind::Evidence,Kind::Claim) => {
                        if supported[e.from] { return Err("multiple supported claims"); }
                        supported[e.from]=true;
                    },
                    Relation::RelatedTo if pair==(Kind::Evidence,Kind::Evidence) => {
                        related_degree[e.from]+=1;
                        if related_degree[e.from]>RELATED_K { return Err("related degree bounds"); }
                    },
                    Relation::Contradicts if matches!(pair,(Kind::Claim,Kind::Claim)|(Kind::Evidence,Kind::Evidence)) => {},
                    _ => return Err("invalid semantic types"),
                }
            }
        }
        if self.nodes.iter().enumerate().any(|(i,n)|matches!(n.kind,Kind::Chunk|Kind::Evidence) && !provenance[i]) {
            return Err("missing provenance parent");
        }
        check_dag(&outgoing,degree)?;
        self.reasoning_order().map(|_| ())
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

pub(crate) fn synthesize_with_threshold(book: &str,book_digest: &str,approval: &str,answer_digest: &str,sources: Vec<Source>,threshold_ppm:u32)
    -> Result<TypedGraph,&'static str> {
    synthesize_multi_book_with_threshold(vec![ApprovedBook{book:book.into(),book_digest:book_digest.into(),
        approval:approval.into(),answer_digest:answer_digest.into(),sources}],threshold_ppm,&[])
}

/// Trusted internal input; database adapter verifies each approval separately.
pub(crate) struct ApprovedBook {
    pub book:String,
    pub book_digest:String,
    pub approval:String,
    pub answer_digest:String,
    pub sources:Vec<Source>,
}

/// Explicit reviewer attestation, not a prediction or independent proof.
pub(crate) struct ApprovedContradiction {
    pub from:EvidenceIdentity,
    pub to:EvidenceIdentity,
    pub approved:bool,
}

pub(crate) fn synthesize_multi_book_with_threshold(mut books:Vec<ApprovedBook>,threshold_ppm:u32,
    contradictions:&[ApprovedContradiction])->Result<TypedGraph,&'static str> {
    if !(1..=1_000_000).contains(&threshold_ppm) { return Err("invalid cosine threshold"); }
    if books.is_empty() || books.len()>MAX_SOURCES || contradictions.len()>MAX_EDGES {
        return Err("typed batch bounds");
    }
    let total=books.iter().try_fold(0usize,|n,b|n.checked_add(b.sources.len())).ok_or("source overflow")?;
    if total>MAX_SOURCES { return Err("typed source bounds"); }
    books.sort_by(|a,b|a.book.cmp(&b.book));
    let mut seen_books=HashSet::new();
    let mut graph=TypedGraph{nodes:Vec::new(),computational:Vec::new(),semantic:Vec::new(),book_labels:Default::default(),related_ranks:Default::default()};
    let mut vectors=Vec::with_capacity(total);
    // Equal approved answer digests share a claim, not merely similar answers.
    let mut claims=std::collections::BTreeMap::<String,Vec<(String,String,usize)>>::new();
    for mut b in books {
        if b.book.is_empty() || b.book.len()>36 || b.approval.is_empty() || b.approval.len()>36 ||
            !hex_digest(&b.book_digest) || !hex_digest(&b.answer_digest) || b.sources.is_empty() ||
            !seen_books.insert(b.book.to_ascii_lowercase()) { return Err("invalid typed book"); }
        b.sources.sort_by(|a,b|a.chunk.cmp(&b.chunk));
        let root=graph.node(EvidenceIdentity::derive("typed-book-v1",&b.book,&b.book_digest),Kind::Book)?;
        graph.book_labels.insert(root,b.book.clone());
        let mut chunks=HashSet::new();
        let mut supports=0;
        for s in b.sources {
            if s.chunk.is_empty() || s.chunk.len()>36 || !hex_digest(&s.digest) || !valid_vector(&s) ||
                !chunks.insert(s.chunk.to_ascii_lowercase()) { return Err("invalid typed chunk/vector"); }
            let chunk_id=EvidenceIdentity::derive(&b.book,&s.chunk,&s.digest);
            let chunk=graph.node(chunk_id,Kind::Chunk)?;
            graph.edge(chunk,root,Relation::DerivedFrom)?;
            let vector_hex:String=s.vector.iter().map(|v|format!("{:02x}",v)).collect();
            let vector_id=EvidenceIdentity::derive(&s.model,&s.version,&vector_hex);
            let evidence=graph.node(EvidenceIdentity::derive("typed-evidence-v1",&chunk_id.to_hex(),&vector_id.to_hex()),Kind::Evidence)?;
            graph.edge(evidence,chunk,Relation::DerivedFrom)?;
            if s.exact_answer && s.digest.eq_ignore_ascii_case(&b.answer_digest) {
                claims.entry(b.answer_digest.to_ascii_lowercase()).or_default().push((b.book.clone(),b.approval.clone(),evidence));
                supports+=1;
            }
            vectors.push(SemanticVector::new(evidence,s)?);
        }
        if supports==0 { return Err("no exact approved claim evidence"); }
    }
    for (digest,supports) in claims {
        // Preserve v1 identity for a single supporting book; multi-book identity
        // binds the sorted set of approved sources and the exact answer digest.
        let (book,approval,_)=&supports[0];
        let id=if supports.iter().all(|(b,a,_)|b==book && a==approval) {
            EvidenceIdentity::derive("typed-claim-v1",book,&format!("{}:{}",approval,digest))
        } else {
            let mut provenance=String::new();
            let mut last=None;
            for (b,a,_) in &supports {
                if last!=Some((b,a)) {
                    provenance.push_str(&format!("{}:{}{}:{}",b.len(),b,a.len(),a));
                    last=Some((b,a));
                }
            }
            EvidenceIdentity::derive("typed-claim-multi-v1",&digest,&provenance)
        };
        let claim=graph.node(id,Kind::Claim)?;
        for (_,_,e) in supports {
            graph.edge(claim,e,Relation::DerivedFrom)?;
            graph.edge(e,claim,Relation::Supports)?;
        }
    }
    // Canonical direction for symmetric explicit contradictions.
    let mut explicit=Vec::new();
    for c in contradictions {
        if !c.approved { return Err("contradiction not approved"); }
        let a=graph.nodes.iter().position(|n|n.id==c.from).ok_or("unknown contradiction source")?;
        let b=graph.nodes.iter().position(|n|n.id==c.to).ok_or("unknown contradiction target")?;
        if a==b || !matches!((graph.nodes[a].kind,graph.nodes[b].kind),(Kind::Claim,Kind::Claim)|(Kind::Evidence,Kind::Evidence)) {
            return Err("invalid contradiction types");
        }
        explicit.push(if graph.nodes[a].id.as_bytes()<graph.nodes[b].id.as_bytes(){(a,b)}else{(b,a)});
    }
    explicit.sort_unstable();
    if explicit.windows(2).any(|w|w[0]==w[1]) { return Err("duplicate contradiction"); }
    for (a,b) in explicit { graph.edge(a,b,Relation::Contradicts)?; }
    related_links(&mut graph,&vectors,threshold_ppm)?;
    graph.validate()?;
    Ok(graph)
}

/// Allocation-free aggregate reporting. Claim analysis uses linear scratch.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum ClaimStatus { Uncontested, Contested, Unsupported }
#[derive(Debug,PartialEq,Eq)]
pub(crate) struct ClaimReport {
    pub claim_id:EvidenceIdentity,
    pub supporting_books:usize,
    pub supporting_evidence:usize,
    pub direct_contradictions:usize,
    pub evidence_contradictions:usize,
    pub status:ClaimStatus,
}
#[derive(Debug,Default,PartialEq,Eq)]
pub(crate) struct SynthesisSummary {
    pub books:usize,pub chunks:usize,pub evidence:usize,pub claims:usize,
    pub derived_from:usize,pub supports:usize,pub related_to:usize,pub contradicts:usize,
}
impl TypedGraph {
    pub(crate) fn summary(&self)->SynthesisSummary {
        let mut s=SynthesisSummary::default();
        for n in &self.nodes {
            match n.kind { Kind::Book=>s.books+=1,Kind::Chunk=>s.chunks+=1,Kind::Evidence=>s.evidence+=1,Kind::Claim=>s.claims+=1 }
        }
        for e in self.computational.iter().chain(&self.semantic) {
            match e.kind { Relation::DerivedFrom=>s.derived_from+=1,Relation::Supports=>s.supports+=1,
                Relation::RelatedTo=>s.related_to+=1,Relation::Contradicts=>s.contradicts+=1 }
        }
        s
    }
    /// Linear analysis of synthesized graphs: each Evidence has exactly one
    /// Chunk parent, each Chunk one Book parent, and at most one supported Claim.
    /// Contradictions are counted once per incident claim, even if both
    /// endpoints support that same claim. Unsupported takes precedence.
    pub(crate) fn analyze_claims(&self)->Vec<ClaimReport> {
        let n=self.nodes.len();
        let mut parent=vec![None;n];
        let mut owner=vec![None;n];
        let mut report_index=vec![None;n];
        let mut reports=Vec::new();
        for (i,node) in self.nodes.iter().enumerate() {
            if node.kind==Kind::Claim {
                report_index[i]=Some(reports.len());
                reports.push(ClaimReport{claim_id:node.id,supporting_books:0,supporting_evidence:0,
                    direct_contradictions:0,evidence_contradictions:0,status:ClaimStatus::Unsupported});
            }
        }
        for e in &self.computational {
            if e.kind==Relation::DerivedFrom && matches!(self.nodes[e.from].kind,Kind::Evidence|Kind::Chunk) {
                parent[e.from]=Some(e.to);
            }
        }
        // Group support edges by claim with a linear adjacency list.
        let mut books_by_claim=vec![Vec::new();reports.len()];
        for e in &self.semantic {
            if e.kind==Relation::Supports {
                let Some(r)=report_index[e.to] else { continue; };
                let Some(book)=parent[e.from].and_then(|chunk|parent[chunk]) else { continue; };
                owner[e.from]=Some(r);
                reports[r].supporting_evidence+=1;
                books_by_claim[r].push(book);
            }
        }
        // Claim-index stamps deduplicate books without hashing or sorting.
        let mut seen=vec![usize::MAX;n];
        for (r,books) in books_by_claim.iter().enumerate() {
            for &book in books {
                if seen[book]!=r {
                    seen[book]=r;
                    reports[r].supporting_books+=1;
                }
            }
        }
        for e in &self.semantic {
            if e.kind!=Relation::Contradicts { continue; }
            if self.nodes[e.from].kind==Kind::Claim {
                for i in [e.from,e.to] {
                    if let Some(r)=report_index[i] { reports[r].direct_contradictions+=1; }
                }
            } else {
                let a=owner[e.from];
                let b=owner[e.to];
                if let Some(r)=a { reports[r].evidence_contradictions+=1; }
                if b!=a {
                    if let Some(r)=b { reports[r].evidence_contradictions+=1; }
                }
            }
        }
        for r in &mut reports {
            r.status=if r.supporting_evidence==0 { ClaimStatus::Unsupported }
                else if r.direct_contradictions!=0 || r.evidence_contradictions!=0 { ClaimStatus::Contested }
                else { ClaimStatus::Uncontested };
        }
        reports
    }
    /// Compatibility wrapper; analysis runs once, not once per claim.
    pub(crate) fn claim_support_counts(&self)->impl Iterator<Item=(EvidenceIdentity,usize)> + '_ {
        self.analyze_claims().into_iter().map(|r|(r.claim_id,r.supporting_books))
    }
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

#[cfg(test)]
mod multi_tests {
    use super::*;
    fn book(id:&str,digest:char)->ApprovedBook {
        let hash=digest.to_string().repeat(64);
        ApprovedBook{book:id.into(),book_digest:"b".repeat(64),approval:format!("approval-{}",id),answer_digest:hash.clone(),
            sources:(0..2).map(|i|Source{chunk:i.to_string(),digest:hash.clone(),vector:1f32.to_le_bytes().to_vec(),
                dim:1,model:"m".into(),version:"1".into(),exact_answer:true}).collect()}
    }
    #[test]
    fn multi_book_shared_claim_and_cross_links() {
        let g=synthesize_multi_book_with_threshold(vec![book("b",'a'),book("a",'a')],900000,&[]).unwrap();
        let h=synthesize_multi_book_with_threshold(vec![book("a",'a'),book("b",'a')],900000,&[]).unwrap();
        assert_eq!(g.nodes.iter().map(|n|n.id).collect::<Vec<_>>(),h.nodes.iter().map(|n|n.id).collect::<Vec<_>>());
        assert_eq!(g.semantic,h.semantic);
        assert_eq!(g.summary(),SynthesisSummary{books:2,chunks:4,evidence:4,claims:1,derived_from:12,supports:4,related_to:12,contradicts:0});
        assert_eq!(g.claim_support_counts().next().unwrap().1,2);
        assert!(g.semantic.iter().any(|e|e.kind==Relation::RelatedTo && e.from==2 && e.to==7));
        assert!(synthesize_multi_book_with_threshold(vec![book("a",'a'),book("A",'a')],900000,&[]).is_err());
    }
    #[test]
    fn linear_claim_reports_multibook_and_unsupported() {
        let mut g=synthesize_multi_book_with_threshold(vec![book("a",'a'),book("b",'a')],900000,&[]).unwrap();
        let r=g.analyze_claims();
        assert_eq!(r.len(),1);
        assert_eq!(r[0].supporting_books,2);
        assert_eq!(r[0].supporting_evidence,4);
        assert_eq!(r[0].status,ClaimStatus::Uncontested);
        assert_eq!(r[0].direct_contradictions,0);
        assert_eq!(r[0].evidence_contradictions,0);
        assert_eq!(g.claim_support_counts().next(),Some((r[0].claim_id,2)));
        g.node(EvidenceIdentity::derive("unsupported","test","claim"),Kind::Claim).unwrap();
        assert!(g.validate().is_ok());
        assert_eq!(g.analyze_claims()[1].status,ClaimStatus::Unsupported);
    }
    #[test]
    fn linear_claim_reports_direct_and_indirect() {
        let input=||vec![book("a",'a'),book("b",'c')];
        let g=synthesize_multi_book_with_threshold(input(),900000,&[]).unwrap();
        let ids:Vec<_>=g.nodes.iter().filter(|n|n.kind==Kind::Claim).map(|n|n.id).collect();
        let ev:Vec<_>=g.nodes.iter().filter(|n|n.kind==Kind::Evidence).map(|n|n.id).collect();
        let direct=ApprovedContradiction{from:ids[0],to:ids[1],approved:true};
        let h=synthesize_multi_book_with_threshold(input(),900000,&[direct]).unwrap();
        for r in h.analyze_claims() {
            assert_eq!(r.status,ClaimStatus::Contested);
            assert_eq!(r.direct_contradictions,1);
            assert_eq!(r.evidence_contradictions,0);
        }
        let cross=ApprovedContradiction{from:ev[0],to:ev[2],approved:true};
        let same=ApprovedContradiction{from:ev[0],to:ev[1],approved:true};
        let h=synthesize_multi_book_with_threshold(input(),900000,&[cross,same]).unwrap();
        let r=h.analyze_claims();
        assert_eq!(r[0].evidence_contradictions,2);
        assert_eq!(r[1].evidence_contradictions,1);
        for x in r {
            assert_eq!(x.status,ClaimStatus::Contested);
            assert_eq!(x.direct_contradictions,0);
            assert_eq!(x.supporting_books,1);
            assert_eq!(x.supporting_evidence,2);
        }
    }
    #[test]
    fn explicit_contradictions_only() {
        let input=||vec![book("a",'a'),book("b",'c')];
        let g=synthesize_multi_book_with_threshold(input(),900000,&[]).unwrap();
        let ids:Vec<_>=g.nodes.iter().filter(|n|n.kind==Kind::Claim).map(|n|n.id).collect();
        assert_eq!(ids.len(),2);
        assert_eq!(g.summary().contradicts,0);
        let mut c=ApprovedContradiction{from:ids[0],to:ids[1],approved:false};
        assert!(synthesize_multi_book_with_threshold(input(),900000,std::slice::from_ref(&c)).is_err());
        c.approved=true;
        let mut h=synthesize_multi_book_with_threshold(input(),900000,std::slice::from_ref(&c)).unwrap();
        assert_eq!(h.summary().contradicts,1);
        assert_eq!(g.computational,h.computational);
        let edge=*h.semantic.iter().find(|e|e.kind==Relation::Contradicts).unwrap();
        h.computational.push(edge);
        assert!(h.validate().is_err());
        c.from=g.nodes[0].id;
        assert!(synthesize_multi_book_with_threshold(input(),900000,&[c]).is_err());
        let evidence:Vec<_>=g.nodes.iter().filter(|n|n.kind==Kind::Evidence).map(|n|n.id).collect();
        let e=ApprovedContradiction{from:evidence[0],to:evidence[1],approved:true};
        assert_eq!(synthesize_multi_book_with_threshold(input(),900000,&[e]).unwrap().summary().contradicts,1);
    }
}

/** One explicitly supplied claim step, not a generated inference or proof. */
#[derive(Debug,PartialEq,Eq)]
pub(crate) struct ReasoningStep {
    pub claim_id: EvidenceIdentity,
    pub premises: Vec<EvidenceIdentity>,
    pub supporting_books: usize,
    pub supporting_evidence: usize,
    pub status: ClaimStatus,
}
#[derive(Debug,PartialEq,Eq)]
pub(crate) struct ReasoningChain {
    pub step: ReasoningStep,
    pub depth: usize,
    pub min_supporting_books: usize,
    pub root_evidence: usize,
    pub contested_ancestors: usize,
    pub status: ClaimStatus,
}

type ReasoningBits = [u64; REASONING_WORDS];
fn reasoning_mark(bits:&mut ReasoningBits,i:usize) { bits[i/64] |= 1u64 << (i%64); }
fn reasoning_union(a:&mut ReasoningBits,b:&ReasoningBits) {
    for (x,y) in a.iter_mut().zip(b) { *x |= *y; }
}
fn reasoning_count(bits:&ReasoningBits)->usize {
    bits.iter().map(|x|x.count_ones() as usize).sum()
}

struct ReasoningOrder {
    claims: Vec<usize>,
    index: Vec<Option<usize>>,
    premises: Vec<Vec<usize>>,
    order: Vec<usize>,
    depth: Vec<usize>,
}

impl TypedGraph {
    // Called only after edge types, indices and uniqueness have been checked.
    // Reverse DerivedFrom (dependent -> premise) for premise-first Kahn order.
    fn reasoning_order(&self)->Result<ReasoningOrder,&'static str> {
        let claims:Vec<_>=self.nodes.iter().enumerate().filter_map(|(i,n)|(n.kind==Kind::Claim).then_some(i)).collect();
        let mut index=vec![None;self.nodes.len()];
        for (r,&i) in claims.iter().enumerate() { index[i]=Some(r); }
        let mut premises=vec![Vec::new();claims.len()];
        let mut children=vec![Vec::new();claims.len()];
        let mut degree=vec![0usize;claims.len()];
        for e in &self.computational {
            if let (Some(a),Some(b))=(index[e.from],index[e.to]) {
                premises[a].push(b);
                children[b].push(a);
                degree[a]+=1;
            }
        }
        let mut queue:VecDeque<_>=degree.iter().enumerate().filter_map(|(i,d)|(*d==0).then_some(i)).collect();
        let mut order=Vec::with_capacity(claims.len());
        let mut depth=vec![0usize;claims.len()];
        while let Some(i)=queue.pop_front() {
            order.push(i);
            for &j in &children[i] {
                depth[j]=depth[j].max(depth[i]+1);
                if depth[j]>MAX_REASONING_DEPTH { return Err("reasoning depth exceeded"); }
                degree[j]-=1;
                if degree[j]==0 { queue.push_back(j); }
            }
        }
        if order.len()!=claims.len() { return Err("reasoning cycle"); }
        Ok(ReasoningOrder{claims,index,premises,order,depth})
    }

    /// Exact distinct evidence and contested-ancestor counts within a fixed
    /// 1024-evidence / 1024-claim universe. Fixed 16-word unions per dependency:
    /// O(V+E) time and scratch under these explicit bounds. No path enumeration.
    /// A base claim has depth zero. Root evidence includes all direct supporting
    /// evidence reachable through the claim and its premises, counted once.
    /// Book counts measure distinct Book identities, not epistemic independence.
    pub(crate) fn analyze_reasoning_chains(&self)->Result<Vec<ReasoningChain>,&'static str> {
        self.validate()?;
        let r=self.reasoning_order()?;
        if r.claims.len()>MAX_REASONING_CLAIMS { return Err("reasoning claim budget"); }
        let mut evidence_index=vec![None;self.nodes.len()];
        let mut count=0;
        for (i,n) in self.nodes.iter().enumerate() {
            if n.kind==Kind::Evidence {
                if count>=MAX_SOURCES { return Err("reasoning evidence budget"); }
                evidence_index[i]=Some(count); count+=1;
            }
        }
        let local=self.analyze_claims();
        let n=r.claims.len();
        let mut roots=vec![[0u64;REASONING_WORDS];n];
        let mut conflicts=vec![[0u64;REASONING_WORDS];n];
        let mut missing=vec![false;n];
        let mut min_books:Vec<_>=local.iter().map(|x|x.supporting_books).collect();
        // Supports must have a matching computational provenance edge to
        // contribute to a reasoning step. Reject mismatched attestations.
        let dependencies:HashSet<_>=self.computational.iter().map(|e|(e.from,e.to)).collect();
        for e in &self.semantic {
            if e.kind==Relation::Supports {
                if !dependencies.contains(&(e.to,e.from)) { return Err("support missing dependency"); }
                reasoning_mark(&mut roots[r.index[e.to].unwrap()],evidence_index[e.from].unwrap());
            }
        }
        let mut reports=Vec::with_capacity(n);
        for &i in &r.order {
            let x=&local[i];
            let own_conflict=x.direct_contradictions!=0 || x.evidence_contradictions!=0;
            let own_status=if own_conflict { ClaimStatus::Contested } else { x.status };
            missing[i]=x.supporting_evidence==0;
            for &p in &r.premises[i] {
                let inherited_roots=roots[p];
                let inherited_conflicts=conflicts[p];
                reasoning_union(&mut roots[i],&inherited_roots);
                reasoning_union(&mut conflicts[i],&inherited_conflicts);
                missing[i]=missing[i] || missing[p];
                min_books[i]=min_books[i].min(min_books[p]);
            }
            // Count strictly ancestral locally contested claims, once each.
            let contested_ancestors=reasoning_count(&conflicts[i]);
            if own_conflict { reasoning_mark(&mut conflicts[i],i); }
            let status=if own_conflict || contested_ancestors>0 { ClaimStatus::Contested }
                else if missing[i] { ClaimStatus::Unsupported } else { ClaimStatus::Uncontested };
            reports.push(ReasoningChain{
                step:ReasoningStep{claim_id:x.claim_id,premises:r.premises[i].iter().map(|&p|self.nodes[r.claims[p]].id).collect(),
                    supporting_books:x.supporting_books,supporting_evidence:x.supporting_evidence,status:own_status},
                depth:r.depth[i],min_supporting_books:min_books[i],root_evidence:reasoning_count(&roots[i]),
                contested_ancestors,status,
            });
        }
        Ok(reports)
    }
}

#[cfg(test)]
mod reasoning_tests {
    use super::*;
    fn add(g:&mut TypedGraph,kind:Kind)->usize {
        g.node(EvidenceIdentity::derive("reasoning-test","node",&g.nodes.len().to_string()),kind).unwrap()
    }
    fn step(g:&mut TypedGraph,book:usize,parents:&[usize])->usize {
        let chunk=add(g,Kind::Chunk);
        let ev=add(g,Kind::Evidence);
        let claim=add(g,Kind::Claim);
        g.edge(chunk,book,Relation::DerivedFrom).unwrap();
        g.edge(ev,chunk,Relation::DerivedFrom).unwrap();
        g.edge(claim,ev,Relation::DerivedFrom).unwrap();
        g.edge(ev,claim,Relation::Supports).unwrap();
        for &p in parents { g.edge(claim,p,Relation::DerivedFrom).unwrap(); }
        claim
    }
    fn empty()->TypedGraph { TypedGraph{nodes:vec![],computational:vec![],semantic:vec![],book_labels:Default::default(),related_ranks:Default::default()} }
    #[test]
    fn reasoning_three_levels() {
        let mut g=empty();
        let book=add(&mut g,Kind::Book);
        let a=step(&mut g,book,&[]);
        let b=step(&mut g,book,&[a]);
        let c=step(&mut g,book,&[b]);
        let r=g.analyze_reasoning_chains().unwrap();
        assert_eq!(r.iter().map(|x|x.depth).collect::<Vec<_>>(),vec![0,1,2]);
        assert_eq!(r[2].step.claim_id,g.nodes[c].id);
        assert_eq!(r[2].root_evidence,3);
        assert_eq!(r[2].min_supporting_books,1);
        assert!(r.iter().all(|x|x.status==ClaimStatus::Uncontested));
    }
    #[test]
    fn reasoning_weakest_link_diamond() {
        let mut g=empty();
        let book=add(&mut g,Kind::Book);
        let a=step(&mut g,book,&[]);
        let b=step(&mut g,book,&[a]);
        let c=step(&mut g,book,&[a]);
        let d=step(&mut g,book,&[b,c]);
        let other=step(&mut g,book,&[]);
        g.edge(a,other,Relation::Contradicts).unwrap();
        let r=g.analyze_reasoning_chains().unwrap();
        let last=r.iter().find(|x|x.step.claim_id==g.nodes[d].id).unwrap();
        assert_eq!(last.status,ClaimStatus::Contested);
        assert_eq!(last.contested_ancestors,1);
        assert_eq!(last.root_evidence,4);
        assert_eq!(last.depth,2);
    }
    #[test]
    fn reasoning_cycle_rejected() {
        let mut g=empty();
        let book=add(&mut g,Kind::Book);
        let a=step(&mut g,book,&[]);
        let b=step(&mut g,book,&[a]);
        g.edge(a,b,Relation::DerivedFrom).unwrap();
        assert!(g.validate().is_err());
        assert!(g.analyze_reasoning_chains().is_err());
    }
    #[test]
    fn reasoning_depth_boundary() {
        let mut g=empty();
        let book=add(&mut g,Kind::Book);
        let mut a=step(&mut g,book,&[]);
        for _ in 0..MAX_REASONING_DEPTH { a=step(&mut g,book,&[a]); }
        assert_eq!(g.analyze_reasoning_chains().unwrap().last().unwrap().depth,16);
        step(&mut g,book,&[a]);
        assert_eq!(g.validate(),Err("reasoning depth exceeded"));
    }
    #[test]
    fn reasoning_missing_support_and_semantic_isolation() {
        let mut g=empty();
        let book=add(&mut g,Kind::Book);
        let a=add(&mut g,Kind::Claim);
        let b=step(&mut g,book,&[a]);
        let r=g.analyze_reasoning_chains().unwrap();
        assert_eq!(r[1].status,ClaimStatus::Unsupported);
        assert_eq!(r[1].min_supporting_books,0);
        g.edge(a,b,Relation::Contradicts).unwrap();
        assert_eq!(g.analyze_reasoning_chains().unwrap()[1].status,ClaimStatus::Contested);
        let e=*g.semantic.last().unwrap();
        g.computational.push(e);
        assert!(g.validate().is_err());
    }
}

/// Trusted reviewer input; approval is an attestation, not a proof.
pub(crate) struct ApprovedDerivation {
    pub dependent: EvidenceIdentity,
    pub premises: Vec<EvidenceIdentity>,
    pub derivation_id: String,
    pub approved: bool,
}
#[derive(Debug,PartialEq,Eq)]
pub(crate) struct DerivationReceipt {
    pub dependent: EvidenceIdentity,
    pub derivation_id: String,
    pub derivation_digest: EvidenceIdentity,
}

/// One conjunctive premise set per dependent; alternative rules are not
/// silently merged. Return graph and receipts together only after validation.
pub(crate) fn synthesize_reasoning_with_threshold(books:Vec<ApprovedBook>,threshold_ppm:u32,
    contradictions:&[ApprovedContradiction],derivations:&[ApprovedDerivation])
    ->Result<(TypedGraph,Vec<DerivationReceipt>),&'static str> {
    let graph=synthesize_multi_book_with_threshold(books,threshold_ppm,contradictions)?;
    apply_approved_derivations(graph,derivations)
}

fn apply_approved_derivations(mut graph:TypedGraph,derivations:&[ApprovedDerivation])
    ->Result<(TypedGraph,Vec<DerivationReceipt>),&'static str> {
    use std::collections::HashMap;
    if derivations.len()>MAX_REASONING_CLAIMS { return Err("derivation budget"); }
    let index:HashMap<_,_>=graph.nodes.iter().enumerate()
        .filter(|(_,n)|n.kind==Kind::Claim).map(|(i,n)|(n.id,i)).collect();
    let mut dependents=HashSet::new();
    let mut ids=HashSet::new();
    let mut receipts=Vec::with_capacity(derivations.len());
    for d in derivations {
        if !d.approved || d.derivation_id.trim().is_empty() || d.derivation_id.len()>256 ||
            d.premises.is_empty() || d.premises.len()>MAX_REASONING_CLAIMS ||
            !ids.insert(d.derivation_id.as_str()) || !dependents.insert(d.dependent) {
            return Err("invalid approved derivation");
        }
        let dependent=*index.get(&d.dependent).ok_or("unknown dependent claim")?;
        let mut premises=d.premises.clone();
        premises.sort_unstable_by(|a,b|a.as_bytes().cmp(b.as_bytes()));
        if premises.windows(2).any(|w|w[0]==w[1]) { return Err("duplicate premise"); }
        // Fixed-width hex identities make concatenation unambiguous. The
        // external derivation ID is metadata, deliberately excluded from hash.
        let mut canonical=String::with_capacity(premises.len()*128);
        for premise in premises {
            let i=*index.get(&premise).ok_or("unknown premise claim")?;
            graph.edge(dependent,i,Relation::DerivedFrom)?;
            canonical.push_str(&premise.to_hex());
        }
        receipts.push(DerivationReceipt{dependent:d.dependent,derivation_id:d.derivation_id.clone(),
            derivation_digest:EvidenceIdentity::derive("typed-derivation-v1",&d.dependent.to_hex(),&canonical)});
    }
    graph.validate()?;
    graph.analyze_reasoning_chains()?;
    receipts.sort_unstable_by(|a,b|a.dependent.as_bytes().cmp(b.dependent.as_bytes()));
    Ok((graph,receipts))
}

#[cfg(test)]
mod derivation_tests {
    use super::*;
    fn books(n:usize)->Vec<ApprovedBook> {
        (0..n).map(|i|{
            let digest=format!("{:064x}",i);
            ApprovedBook{book:format!("b{}",i),book_digest:"b".repeat(64),approval:format!("a{}",i),
                answer_digest:digest.clone(),sources:vec![Source{chunk:"c".into(),digest,
                vector:1f32.to_le_bytes().to_vec(),dim:1,model:"m".into(),version:"1".into(),exact_answer:true}]}
        }).collect()
    }
    fn claims(n:usize)->Vec<EvidenceIdentity> {
        synthesize_multi_book_with_threshold(books(n),900000,&[]).unwrap().nodes.into_iter()
            .filter(|n|n.kind==Kind::Claim).map(|n|n.id).collect()
    }
    fn rule(c:EvidenceIdentity,p:Vec<EvidenceIdentity>,id:&str)->ApprovedDerivation {
        ApprovedDerivation{dependent:c,premises:p,derivation_id:id.into(),approved:true}
    }
    #[test]
    fn derivation_multilevel_and_digest() {
        let c=claims(4);
        let a=rule(c[2],vec![c[0],c[1]],"first");
        let b=rule(c[3],vec![c[2]],"second");
        let (g,r)=synthesize_reasoning_with_threshold(books(4),900000,&[],&[a,b]).unwrap();
        let (_,s)=synthesize_reasoning_with_threshold(books(4),900000,&[],
            &[rule(c[3],vec![c[2]],"renamed2"),rule(c[2],vec![c[1],c[0]],"renamed1")]).unwrap();
        assert_eq!(r.iter().map(|x|x.derivation_digest).collect::<Vec<_>>(),
            s.iter().map(|x|x.derivation_digest).collect::<Vec<_>>());
        let reports=g.analyze_reasoning_chains().unwrap();
        let last=reports.iter().find(|x|x.step.claim_id==c[3]).unwrap();
        assert_eq!(last.depth,2); assert_eq!(last.root_evidence,4);
    }
    #[test]
    fn derivation_rejects_invalid_inputs() {
        let c=claims(2);
        let mut unapproved=rule(c[1],vec![c[0]],"a"); unapproved.approved=false;
        for rules in [vec![unapproved],vec![rule(c[1],vec![c[0],c[0]],"a")],
            vec![rule(c[1],vec![EvidenceIdentity::derive("missing","","")],"a")],
            vec![rule(c[1],vec![c[0]],"a"),rule(c[0],vec![c[1]],"b")]] {
            assert!(synthesize_reasoning_with_threshold(books(2),900000,&[],&rules).is_err());
        }
    }
    #[test]
    fn derivation_depth_limit() {
        let c=claims(18);
        let rules:Vec<_>=(1..18).map(|i|rule(c[i],vec![c[i-1]],&i.to_string())).collect();
        assert!(synthesize_reasoning_with_threshold(books(18),900000,&[],&rules[..16]).is_ok());
        assert!(synthesize_reasoning_with_threshold(books(18),900000,&[],&rules).is_err());
    }
}
