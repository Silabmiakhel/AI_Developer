
 //! Governed teacher trace ranking; no training, persistence or automatic admission.
use super::{identity::EvidenceIdentity,typed_synthesis::{self,ApprovedBook,ApprovedContradiction,ApprovedDerivation,ClaimStatus,ReasoningChain,MAX_SOURCES}};
use std::collections::{HashMap,HashSet};

pub(crate) struct TeacherTrace {
    pub trace_id:String,
    pub teacher_model:String,
    pub teacher_version:String,
    pub dependent:EvidenceIdentity,
    pub premises:Vec<EvidenceIdentity>,
    pub reasoning_summary_digest:String,
    pub operator_approved:bool,
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum ExperienceVerdict { Distilled, QuarantinedContested, RejectedUnsupported }
impl ExperienceVerdict {
    pub(crate) fn label(self)->&'static str {
        match self { Self::Distilled=>"distilled",Self::QuarantinedContested=>"quarantined_contested",Self::RejectedUnsupported=>"rejected_unsupported" }
    }
}
#[derive(Debug,PartialEq,Eq)]
pub(crate) struct DistilledExperience {
    pub experience_id:EvidenceIdentity,
    pub target_claim:EvidenceIdentity,
    pub verdict:ExperienceVerdict,
    pub confidence_ppm:u32,
    pub depth:usize,
    pub min_supporting_books:usize,
    pub root_evidence:usize,
    pub contested_ancestors:usize,
    pub teacher_model:String,
    pub teacher_version:String,
    pub trace_id:String,
    pub derivation_digest:EvidenceIdentity,
}
fn field(s:&str,max:usize)->bool {
    !s.trim().is_empty() && s.len()<=max && !s.chars().any(char::is_control)
}
fn classify(r:&ReasoningChain)->(ExperienceVerdict,u32) {
    if r.status==ClaimStatus::Contested || r.contested_ancestors>0 {
        return (ExperienceVerdict::QuarantinedContested,0);
    }
    if r.status==ClaimStatus::Unsupported || r.min_supporting_books==0 || r.root_evidence==0 {
        return (ExperienceVerdict::RejectedUnsupported,0);
    }
    // Saturating support, conservative depth discount; bounded integer arithmetic.
    let b=r.min_supporting_books.min(MAX_SOURCES) as u64;
    let e=r.root_evidence.min(MAX_SOURCES) as u64;
    let depth=r.depth.min(typed_synthesis::MAX_REASONING_DEPTH) as u64;
    let score=1_000_000u64*b*e*16/((b+1)*(e+2)*(16+depth));
    (ExperienceVerdict::Distilled,score as u32)
}
pub(crate) fn distill_teacher_traces(books:Vec<ApprovedBook>,threshold_ppm:u32,
    contradictions:&[ApprovedContradiction],traces:&[TeacherTrace])
    ->Result<Vec<DistilledExperience>,&'static str> {
    if traces.is_empty() || traces.len()>MAX_SOURCES { return Err("teacher trace budget"); }
    let mut ids=HashSet::new();
    let mut rules=Vec::with_capacity(traces.len());
    for t in traces {
        if !t.operator_approved || !field(&t.trace_id,256) || !field(&t.teacher_model,512) ||
            !field(&t.teacher_version,256) || !ids.insert(t.trace_id.as_str()) ||
            t.reasoning_summary_digest.len()!=64 || !t.reasoning_summary_digest.bytes().all(|b|b.is_ascii_hexdigit()) ||
            t.premises.is_empty() || t.premises.len()>MAX_SOURCES {
            return Err("invalid teacher trace");
        }
        rules.push(ApprovedDerivation{dependent:t.dependent,premises:t.premises.clone(),
            derivation_id:t.trace_id.clone(),approved:true});
    }
    let (graph,receipts)=typed_synthesis::synthesize_reasoning_with_threshold(books,threshold_ppm,contradictions,&rules)?;
    let reports=graph.analyze_reasoning_chains()?;
    let by_claim:HashMap<_,_>=reports.iter().map(|r|(r.step.claim_id,r)).collect();
    let by_receipt:HashMap<_,_>=receipts.iter().map(|r|(r.dependent,r)).collect();
    let mut out=Vec::with_capacity(traces.len());
    for t in traces {
        let r=by_claim.get(&t.dependent).ok_or("missing reasoning report")?;
        let receipt=by_receipt.get(&t.dependent).ok_or("missing derivation receipt")?;
        let mut canonical=String::new();
        for f in [&t.trace_id,&t.teacher_model,&t.teacher_version,&t.reasoning_summary_digest.to_ascii_lowercase()] {
            canonical.push_str(&format!("{}:{}",f.len(),f));
        }
        let experience_id=EvidenceIdentity::derive("teacher-experience-v1",&receipt.derivation_digest.to_hex(),&canonical);
        let (verdict,confidence_ppm)=classify(r);
        out.push(DistilledExperience{experience_id,target_claim:t.dependent,verdict,confidence_ppm,depth:r.depth,
            min_supporting_books:r.min_supporting_books,root_evidence:r.root_evidence,
            contested_ancestors:r.contested_ancestors,teacher_model:t.teacher_model.clone(),
            teacher_version:t.teacher_version.clone(),trace_id:t.trace_id.clone(),derivation_digest:receipt.derivation_digest});
    }
    out.sort_unstable_by(|a,b|b.confidence_ppm.cmp(&a.confidence_ppm).then_with(||a.experience_id.as_bytes().cmp(b.experience_id.as_bytes())));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use typed_synthesis::Source;
    fn books()->Vec<ApprovedBook> {
        (0..4).map(|i|{
            let digest=format!("{:064x}",i);
            ApprovedBook{book:format!("b{}",i),book_digest:"b".repeat(64),approval:format!("a{}",i),
                answer_digest:digest.clone(),sources:vec![Source{chunk:"c".into(),digest,
                vector:1f32.to_le_bytes().to_vec(),dim:1,model:"m".into(),version:"1".into(),exact_answer:true}]}
        }).collect()
    }
    fn claims()->Vec<EvidenceIdentity> {
        typed_synthesis::synthesize_multi_book_with_threshold(books(),900000,&[]).unwrap()
            .analyze_claims().into_iter().map(|r|r.claim_id).collect()
    }
    fn trace(id:&str,dependent:EvidenceIdentity,premises:Vec<EvidenceIdentity>)->TeacherTrace {
        TeacherTrace{trace_id:id.into(),teacher_model:"teacher".into(),teacher_version:"1".into(),
            dependent,premises,reasoning_summary_digest:"a".repeat(64),operator_approved:true}
    }
    #[test]
    fn teacher_multilevel_and_canonical_identity() {
        let c=claims();
        let a=distill_teacher_traces(books(),900000,&[],&[trace("a",c[2],vec![c[0],c[1]]),trace("b",c[3],vec![c[2]])]).unwrap();
        let b=distill_teacher_traces(books(),900000,&[],&[trace("b",c[3],vec![c[2]]),trace("a",c[2],vec![c[1],c[0]])]).unwrap();
        assert_eq!(a,b);
        let r=a.iter().find(|r|r.depth==2).unwrap();
        assert_eq!(r.verdict,ExperienceVerdict::Distilled);
        assert_eq!(r.root_evidence,4);
        assert_eq!(r.confidence_ppm,296296);
    }
    #[test]
    fn teacher_contested_ancestor() {
        let c=claims();
        let r=distill_teacher_traces(books(),900000,&[ApprovedContradiction{from:c[0],to:c[1],approved:true}],
            &[trace("a",c[2],vec![c[0]]),trace("b",c[3],vec![c[2]])]).unwrap();
        assert!(r.iter().all(|r|r.verdict==ExperienceVerdict::QuarantinedContested && r.confidence_ppm==0 && r.contested_ancestors==1));
    }
    #[test]
    fn teacher_invalid_and_cycle() {
        let c=claims();
        let mut t=trace("a",c[1],vec![c[0]]); t.operator_approved=false;
        assert!(distill_teacher_traces(books(),900000,&[],&[t]).is_err());
        assert!(distill_teacher_traces(books(),900000,&[],&[trace("a",c[1],vec![c[0]]),trace("b",c[0],vec![c[1]])]).is_err());
        assert!(distill_teacher_traces(books(),900000,&[],&[trace("a",c[1],vec![c[0],c[0]])]).is_err());
    }
    #[test]
    fn teacher_unsupported_gate() {
        let id=claims()[0];
        let r=ReasoningChain{step:typed_synthesis::ReasoningStep{claim_id:id,premises:vec![],supporting_books:0,supporting_evidence:0,status:ClaimStatus::Unsupported},
            depth:0,min_supporting_books:0,root_evidence:0,contested_ancestors:0,status:ClaimStatus::Unsupported};
        assert_eq!(classify(&r),(ExperienceVerdict::RejectedUnsupported,0));
    }
}
