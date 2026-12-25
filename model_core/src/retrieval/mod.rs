//! Synchronous candidate retrieval; candidates are not approved evidence.
use std::collections::{BTreeSet,BTreeMap};
pub const MAX_TOP_K:usize=50;
#[derive(Clone,Debug,PartialEq,Eq)]
pub struct RetrievalCandidate {
    pub chunk_id:String,pub book_id:String,pub score_ppm:u32,
    pub lexical_rank:Option<u32>,pub vector_rank:Option<u32>,pub backend:&'static str,
}
#[derive(Clone,Debug)]
pub struct RetrievalQuery {
    pub text:String,pub vector:Option<Vec<f32>>,pub allowed_book_ids:BTreeSet<String>,
    pub top_k:usize,
    /// Ranked chunk IDs supplied by an upstream vector backend, rank starts at one.
    pub vector_ranked_chunk_ids:Vec<String>,
}
fn valid_id(s:&str)->bool{!s.is_empty()&&s.len()<=36&&s.is_ascii()&&s.trim()==s&&!s.bytes().any(|b|b.is_ascii_control())}
impl RetrievalQuery {
    pub fn validate(&self)->Result<(),String>{
        if !(1..=MAX_TOP_K).contains(&self.top_k)||self.text.len()>8192||self.allowed_book_ids.len()>1024||
            self.allowed_book_ids.iter().any(|s|!valid_id(s))||self.vector_ranked_chunk_ids.len()>MAX_TOP_K||
            self.vector_ranked_chunk_ids.iter().any(|s|!valid_id(s))||
            self.vector_ranked_chunk_ids.iter().collect::<BTreeSet<_>>().len()!=self.vector_ranked_chunk_ids.len()||
            self.vector.as_ref().is_some_and(|v|v.is_empty()||v.len()>4096||v.iter().any(|x|!x.is_finite())){
            return Err("invalid retrieval query".into());
        }
        Ok(())
    }
}
pub trait SemanticCandidateRetriever {
    fn retrieve_candidates(&self,query:&RetrievalQuery)->Result<Vec<RetrievalCandidate>,String>;
}
pub trait CandidateReranker {
    fn rerank(&self,query:&RetrievalQuery,candidates:Vec<RetrievalCandidate>)->Result<Vec<RetrievalCandidate>,String>;
}
/// Fixed two-channel maximum 2/61. Missing channels contribute zero.
/// Exact rational arithmetic, one final floor, no floating-point fusion.
pub fn fuse_rrf_ppm(lexical:Option<u32>,vector:Option<u32>)->Result<u32,String>{
    for rank in [lexical,vector].into_iter().flatten(){
        if !(1..=MAX_TOP_K as u32).contains(&rank){return Err("invalid rank".into());}
    }
    let (a,b)=(lexical.map(|r|60+r as u64),vector.map(|r|60+r as u64));
    Ok(match (a,b){
        (Some(a),Some(b))=>61_000_000*(a+b)/(2*a*b),
        (Some(a),None)|(None,Some(a))=>61_000_000/(2*a),
        (None,None)=>0,
    } as u32)
}
pub struct DeterministicRrfReranker;
impl CandidateReranker for DeterministicRrfReranker{
    fn rerank(&self,query:&RetrievalQuery,candidates:Vec<RetrievalCandidate>)->Result<Vec<RetrievalCandidate>,String>{
        query.validate()?;
        if candidates.len()>2*MAX_TOP_K{return Err("candidate budget".into());}
        let mut unique:BTreeMap<String,RetrievalCandidate>=BTreeMap::new();
        for c in candidates{
            if !valid_id(&c.chunk_id)||!query.allowed_book_ids.contains(&c.book_id)||c.score_ppm>1_000_000||
                (c.lexical_rank.is_none()&&c.vector_rank.is_none()){return Err("invalid candidate".into());}
            fuse_rrf_ppm(c.lexical_rank,c.vector_rank)?;
            if let Some(old)=unique.get_mut(&c.chunk_id){
                if old.book_id!=c.book_id{return Err("conflicting candidate book".into());}
                let best=|a:Option<u32>,b:Option<u32>|match(a,b){(Some(a),Some(b))=>Some(a.min(b)),(a,b)=>a.or(b)};
                old.lexical_rank=best(old.lexical_rank,c.lexical_rank);
                old.vector_rank=best(old.vector_rank,c.vector_rank);
                if old.backend!=c.backend{old.backend="hybrid";}
            }else{unique.insert(c.chunk_id.clone(),c);}
        }
        let mut out:Vec<_>=unique.into_values().collect();
        for c in &mut out{c.score_ppm=fuse_rrf_ppm(c.lexical_rank,c.vector_rank)?;}
        out.sort_unstable_by(|a,b|b.score_ppm.cmp(&a.score_ppm).then_with(||a.book_id.cmp(&b.book_id)).then_with(||a.chunk_id.cmp(&b.chunk_id)));
        out.truncate(query.top_k);Ok(out)
    }
}
#[test]
fn opt14_1_rrf_and_pluggable_retriever_contract(){
    assert_eq!(fuse_rrf_ppm(Some(1),Some(1)).unwrap(),1_000_000);
    assert_eq!(fuse_rrf_ppm(Some(1),None).unwrap(),500_000);
    assert_eq!(fuse_rrf_ppm(Some(2),Some(3)).unwrap(),976062);
    assert!(fuse_rrf_ppm(Some(0),None).is_err());
    assert!(fuse_rrf_ppm(None,Some(51)).is_err());
    struct Mock(bool);
    impl SemanticCandidateRetriever for Mock{
        fn retrieve_candidates(&self,q:&RetrievalQuery)->Result<Vec<RetrievalCandidate>,String>{
            DeterministicRrfReranker.rerank(q,vec![RetrievalCandidate{chunk_id:"c".into(),book_id:"b".into(),score_ppm:0,lexical_rank:if self.0{Some(1)}else{None},vector_rank:if self.0{None}else{Some(1)},backend:"mock"}])
        }
    }
    let mut q=RetrievalQuery{text:"test".into(),vector:None,allowed_book_ids:["b".to_owned()].into_iter().collect(),top_k:50,vector_ranked_chunk_ids:vec![]};
    for engine in [&Mock(true) as &dyn SemanticCandidateRetriever,&Mock(false)]{
        assert_eq!(engine.retrieve_candidates(&q).unwrap()[0].score_ppm,500_000);
    }
    q.top_k=51;assert!(Mock(true).retrieve_candidates(&q).is_err());
    q.top_k=0;assert!(q.validate().is_err());
}

/// Each index is scoped to one allowed book. MySQL rechecks current eligibility.
pub struct FaissMysqlHybridRetriever<'a>{
    pub db:&'a crate::mysql::Mysql,
    pub indexes:Vec<(String,crate::faiss::FaissStore)>,
}
impl FaissMysqlHybridRetriever<'_>{
    pub fn vector_hits(&self,q:&RetrievalQuery)->Result<Vec<(String,f32)>,String>{
        q.validate()?;
        let Some(vector)=q.vector.as_ref() else{return Ok(vec![]);};
        let mut hits=BTreeMap::<String,f32>::new();
        for (book,index) in &self.indexes{
            if !q.allowed_book_ids.contains(book){continue;}
            for (id,distance) in index.search(vector,MAX_TOP_K)?{
                hits.entry(id).and_modify(|old|*old=old.min(distance)).or_insert(distance);
            }
        }
        let mut out:Vec<_>=hits.into_iter().collect();
        out.sort_by(|a,b|a.1.total_cmp(&b.1).then_with(||a.0.cmp(&b.0)));
        out.truncate(MAX_TOP_K);Ok(out)
    }
    pub fn retrieve_with_distances(&self,q:&RetrievalQuery)->Result<(Vec<RetrievalCandidate>,BTreeMap<String,f32>),String>{
        let hits=self.vector_hits(q)?;
        let mut query=q.clone();
        query.vector_ranked_chunk_ids=hits.iter().map(|(id,_)|id.clone()).collect();
        let candidates=crate::mysql::MysqlLexicalHybridRetriever{db:self.db}.retrieve_candidates(&query)?;
        Ok((candidates,hits.into_iter().collect()))
    }
}
impl SemanticCandidateRetriever for FaissMysqlHybridRetriever<'_>{
    fn retrieve_candidates(&self,q:&RetrievalQuery)->Result<Vec<RetrievalCandidate>,String>{
        Ok(self.retrieve_with_distances(q)?.0)
    }
}

pub struct GlobalFaissMysqlHybridRetriever<'a>{
    pub db:&'a crate::mysql::Mysql,
    pub index:&'a crate::faiss::FaissStore,
}
impl GlobalFaissMysqlHybridRetriever<'_>{
    pub fn retrieve_with_distances(&self,q:&RetrievalQuery)->Result<(Vec<RetrievalCandidate>,BTreeMap<String,f32>),String>{
        q.validate()?;
        let mut hits=Vec::new();
        if let Some(vector)=q.vector.as_ref(){
            let mut raw=self.index.search(vector,200)?;
            raw.sort_by(|a,b|a.1.total_cmp(&b.1).then_with(||a.0.cmp(&b.0)));
            let mut seen=BTreeSet::new();
            raw.retain(|(id,_)|seen.insert(id.clone()));
            let ids:Vec<_>=raw.iter().map(|(id,_)|id.clone()).collect();
            let owners=self.db.chunk_books_by_ids(&ids)?;
            for (id,distance) in raw{
                if owners.get(&id).is_some_and(|book|q.allowed_book_ids.contains(book)){
                    hits.push((id,distance));
                    if hits.len()==MAX_TOP_K{break;}
                }
            }
        }
        let mut query=q.clone();query.vector_ranked_chunk_ids=hits.iter().map(|(id,_)|id.clone()).collect();
        let candidates=crate::mysql::MysqlLexicalHybridRetriever{db:self.db}.retrieve_candidates(&query)?;
        Ok((candidates,hits.into_iter().collect()))
    }
}
impl SemanticCandidateRetriever for GlobalFaissMysqlHybridRetriever<'_>{
    fn retrieve_candidates(&self,q:&RetrievalQuery)->Result<Vec<RetrievalCandidate>,String>{Ok(self.retrieve_with_distances(q)?.0)}
}
