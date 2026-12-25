//! Explicit internal typed synthesis; no policy publication or training.
use super::CycleApproval;
use crate::kernel::evidence::typed_synthesis::{self,TypedGraph,ApprovedBook,ApprovedContradiction,MAX_SOURCES};

pub(crate) fn synthesize_kb_claim(db: &crate::mysql::Mysql, approval: &CycleApproval,
    book: &str, approval_id: &str) -> Result<TypedGraph,&'static str> {
    if !approval.is_approved() { return Err("cycle not approved"); }
    super::validate_kb_selections(&[(book,approval_id)])?;
    let (book_digest,answer_digest,sources)=db.deputy_typed_sources(book,approval_id).map_err(|_|"typed KB read failed")?;
    typed_synthesis::synthesize(book,&book_digest,approval_id,&answer_digest,sources)
}
#[cfg(test)]
mod tests {
    #[test]
    fn synthesis_keeps_learning_disabled() {
        let json=crate::json::Json::parse(&super::super::settings_json(None)).unwrap();
        assert_eq!(json.get("settings").unwrap().get_bool("automatic_learning"),Some(false));
    }
}

/// Each selection must have its own current single-book approval. Equal exact
/// approved answers may share a claim. Contradictions are trusted attestations.
pub(crate) fn synthesize_kb_multi_claim(db:&crate::mysql::Mysql,approval:&CycleApproval,
    selections:&[(&str,&str)],threshold_ppm:u32,contradictions:&[ApprovedContradiction])
    ->Result<TypedGraph,&'static str> {
    if !approval.is_approved() { return Err("cycle not approved"); }
    super::validate_kb_selections(selections)?;
    let mut books=Vec::with_capacity(selections.len());
    let mut remaining=MAX_SOURCES;
    for &(book,id) in selections {
        if remaining==0 { return Err("typed source bounds"); }
        let (book_digest,answer_digest,sources)=db.deputy_typed_sources(book,id).map_err(|_|"typed KB read failed")?;
        if sources.len()>remaining { return Err("typed source bounds"); }
        remaining-=sources.len();
        books.push(ApprovedBook{book:book.into(),book_digest,approval:id.into(),answer_digest,sources});
    }
    typed_synthesis::synthesize_multi_book_with_threshold(books,threshold_ppm,contradictions)
}
#[cfg(test)]
#[test]
fn multi_synthesis_keeps_learning_disabled() {
    let json=crate::json::Json::parse(&super::settings_json(None)).unwrap();
    assert_eq!(json.get("settings").unwrap().get_bool("automatic_learning"),Some(false));
}

pub(crate) fn run_typed_synthesis_cycle(db:&crate::mysql::Mysql,approval:&CycleApproval,
    selections:&[(&str,&str)],threshold_ppm:u32)->Result<String,&'static str> {
    super::validate_kb_selections(selections)?;
    let graph=if selections.len()==1 && threshold_ppm==typed_synthesis::DEFAULT_THRESHOLD_PPM {
        synthesize_kb_claim(db,approval,selections[0].0,selections[0].1)?
    } else { synthesize_kb_multi_claim(db,approval,selections,threshold_ppm,&[])? };
    let mut out=typed_synthesis_report_json(&graph)?;
    out.pop();
    out.push_str(",\"persisted_skill_library\":");
    out.push_str(&persisted_governed_skill_library_json(db)?);
    out.push('}');
    if out.len()>256*1024{return Err("typed report byte budget");}
    Ok(out)
}

/// Only fixed keys, numeric counts, enum literals and hexadecimal identities.
/// Reject oversized reports rather than silently truncating claims.
pub(crate) fn typed_synthesis_report_json(graph:&TypedGraph)->Result<String,&'static str> {
    use std::fmt::Write;
    use typed_synthesis::ClaimStatus;
    const MAX_JSON:usize=256*1024;
    let chains=graph.analyze_reasoning_chains()?;
    let s=graph.summary();
    let mut out=format!(r#"{{"ok":true,"automatic_learning":false,"summary":{{"books":{},"chunks":{},"evidence":{},"claims":{},"derived_from":{},"supports":{},"related_to":{},"contradicts":{}}},"claims":["#,
        s.books,s.chunks,s.evidence,s.claims,s.derived_from,s.supports,s.related_to,s.contradicts);
    for (i,r) in graph.analyze_claims().into_iter().enumerate() {
        let status=match r.status { ClaimStatus::Uncontested=>"uncontested",ClaimStatus::Contested=>"contested",ClaimStatus::Unsupported=>"unsupported" };
        if i!=0 { out.push(','); }
        write!(&mut out,r#"{{"claim_id":"{}","supporting_books":{},"supporting_evidence":{},"direct_contradictions":{},"evidence_contradictions":{},"status":"{}"}}"#,
            r.claim_id.to_hex(),r.supporting_books,r.supporting_evidence,r.direct_contradictions,r.evidence_contradictions,status).map_err(|_|"report serialization failed")?;
        if out.len()>MAX_JSON-2 { return Err("typed report byte budget"); }
    }
    out.push_str(r#"],"reasoning_chains":["#);
    for (i,r) in chains.into_iter().enumerate() {
        if i!=0 { out.push(','); }
        write!(&mut out,r#"{{"claim_id":"{}","premises":["#,r.step.claim_id.to_hex()).map_err(|_|"report serialization failed")?;
        for (j,id) in r.step.premises.iter().enumerate() {
            if j!=0 { out.push(','); }
            write!(&mut out,r#""{}""#,id.to_hex()).map_err(|_|"report serialization failed")?;
            if out.len()>MAX_JSON-2 { return Err("typed report byte budget"); }
        }
        let status=match r.status { ClaimStatus::Uncontested=>"uncontested",ClaimStatus::Contested=>"contested",ClaimStatus::Unsupported=>"unsupported" };
        write!(&mut out,r#"],"depth":{},"min_supporting_books":{},"root_evidence":{},"contested_ancestors":{},"status":"{}"}}"#,
            r.depth,r.min_supporting_books,r.root_evidence,r.contested_ancestors,status).map_err(|_|"report serialization failed")?;
        if out.len()>MAX_JSON-2 { return Err("typed report byte budget"); }
    }
    out.push_str("],\"skill_library\":");
    out.push_str(&governed_skill_library_json(&[],&[])?);
    out.push_str(",\"discovery_and_capabilities\":");
    out.push_str(&discovery_and_capability_report_json(graph,&[],&[],&[])?);
    out.push('}');
    if out.len()>MAX_JSON { return Err("typed report byte budget"); }
    Ok(out)
}

#[cfg(test)]
#[test]
fn reasoning_json_contract() {
    use typed_synthesis::{Source,ApprovedDerivation};
    let books=|| (0..2).map(|i| {
        let digest=format!("{:064x}",i);
        ApprovedBook{book:format!("b{}",i),book_digest:"b".repeat(64),approval:format!("a{}",i),
            answer_digest:digest.clone(),sources:vec![Source{chunk:"c".into(),digest,vector:1f32.to_le_bytes().to_vec(),
                dim:1,model:"m".into(),version:"1".into(),exact_answer:true}]}
    }).collect::<Vec<_>>();
    let base=typed_synthesis::synthesize_multi_book_with_threshold(books(),900000,&[]).unwrap();
    let ids:Vec<_>=base.analyze_claims().into_iter().map(|r|r.claim_id).collect();
    let (g,_)=typed_synthesis::synthesize_reasoning_with_threshold(books(),900000,&[],
        &[ApprovedDerivation{dependent:ids[1],premises:vec![ids[0]],derivation_id:"test".into(),approved:true}]).unwrap();
    let out=typed_synthesis_report_json(&g).unwrap();
    assert_eq!(out,typed_synthesis_report_json(&g).unwrap());
    let json=crate::json::Json::parse(&out).unwrap();
    assert_eq!(json.get_bool("automatic_learning"),Some(false));
    assert!(json.get("reasoning_chains").is_some());
    assert!(out.contains(&format!(r#""premises":["{}"],"depth":1,"min_supporting_books":1,"root_evidence":2"#,ids[0].to_hex())));
    assert!(out.len()<=256*1024);
}

pub(crate) fn teacher_distillation_report_json(experiences:&[crate::kernel::evidence::experience_distillation::DistilledExperience])->Result<String,&'static str> {
    use std::fmt::Write;
    use crate::kernel::evidence::experience_distillation::ExperienceVerdict;
    const MAX_JSON:usize=256*1024;
    if experiences.len()>MAX_SOURCES { return Err("teacher report count budget"); }
    let mut ordered:Vec<_>=experiences.iter().collect();
    ordered.sort_unstable_by(|a,b|b.confidence_ppm.cmp(&a.confidence_ppm).then_with(||a.experience_id.as_bytes().cmp(b.experience_id.as_bytes())));
    if ordered.windows(2).any(|w|w[0].experience_id==w[1].experience_id) { return Err("duplicate experience"); }
    let distilled=ordered.iter().filter(|r|r.verdict==ExperienceVerdict::Distilled).count();
    let quarantined=ordered.iter().filter(|r|r.verdict==ExperienceVerdict::QuarantinedContested).count();
    let mut out=format!(r#"{{"ok":true,"automatic_learning":false,"distilled":{},"quarantined_contested":{},"rejected_unsupported":{},"experiences":["#,distilled,quarantined,ordered.len()-distilled-quarantined);
    for (i,r) in ordered.into_iter().enumerate() {
        if i!=0 { out.push(','); }
        write!(&mut out,r#"{{"experience_id":"{}","derivation_digest":"{}","verdict":"{}","confidence_ppm":{},"depth":{},"min_supporting_books":{},"root_evidence":{},"contested_ancestors":{}}}"#,
            r.experience_id.to_hex(),r.derivation_digest.to_hex(),r.verdict.label(),r.confidence_ppm,r.depth,r.min_supporting_books,r.root_evidence,r.contested_ancestors).map_err(|_|"teacher report serialization")?;
        if out.len()>MAX_JSON-2 { return Err("teacher report byte budget"); }
    }
    out.push_str("]}");
    Ok(out)
}
#[cfg(test)]
#[test]
fn teacher_report_contract() {
    use crate::kernel::evidence::{experience_distillation::{DistilledExperience,ExperienceVerdict},identity::EvidenceIdentity};
    let id=EvidenceIdentity::derive("test","teacher","experience");
    let r=DistilledExperience{experience_id:id,target_claim:id,derivation_digest:id,verdict:ExperienceVerdict::Distilled,
        confidence_ppm:250000,depth:1,min_supporting_books:1,root_evidence:2,contested_ancestors:0,
        teacher_model:"m".into(),teacher_version:"1".into(),trace_id:"t".into()};
    let out=teacher_distillation_report_json(&[r]).unwrap();
    let json=crate::json::Json::parse(&out).unwrap();
    assert_eq!(json.get_bool("automatic_learning"),Some(false));
    assert!(json.get("experiences").is_some());
    assert!(out.contains(r#""distilled":1,"quarantined_contested":0,"rejected_unsupported":0"#));
}

pub(crate) fn governed_skill_library_json(experiences:&[crate::kernel::evidence::experience_distillation::DistilledExperience],
    trace_premises:&[(crate::kernel::evidence::identity::EvidenceIdentity,Vec<crate::kernel::evidence::identity::EvidenceIdentity>)])
    ->Result<String,&'static str> {
    let (calibrations,skills)=crate::kernel::evidence::skill_synthesis::synthesize_governed_skills(experiences,trace_premises)?;
    serialize_skill_library(&calibrations,&skills)
}
fn serialize_skill_library(calibrations:&[crate::kernel::evidence::skill_synthesis::TeacherCalibration],skills:&[crate::kernel::evidence::skill_synthesis::DistilledSkill])->Result<String,&'static str>{
    use std::fmt::Write;
    const MAX_JSON:usize=256*1024;
    let mut out=String::from(r#"{"ok":true,"automatic_learning":false,"skill_execution":false,"teacher_calibrations":["#);
    for (i,c) in calibrations.iter().enumerate() {
        if i!=0 {out.push(',');}
        write!(&mut out,r#"{{"teacher_model":{},"teacher_version":{},"distilled_count":{},"contested_count":{},"unsupported_count":{},"reliability_ppm":{}}}"#,
            crate::json::json_string(&c.teacher_model),crate::json::json_string(&c.teacher_version),
            c.distilled_count,c.contested_count,c.unsupported_count,c.reliability_ppm).map_err(|_|"skill report serialization")?;
        if out.len()>MAX_JSON-2 {return Err("skill report byte budget");}
    }
    out.push_str(r#"],"skills":["#);
    for (i,s) in skills.iter().enumerate() {
        if i!=0 {out.push(',');}
        write!(&mut out,r#"{{"skill_id":"{}","target_claim":"{}","required_premises":["#,s.skill_id.to_hex(),s.target_claim.to_hex()).map_err(|_|"skill report serialization")?;
        for (j,id) in s.required_premises.iter().enumerate() {
            if j!=0 {out.push(',');}
            write!(&mut out,r#""{}""#,id.to_hex()).map_err(|_|"skill report serialization")?;
            if out.len()>MAX_JSON-2 {return Err("skill report byte budget");}
        }
        out.push_str(r#"],"supporting_experiences":["#);
        for (j,id) in s.supporting_experiences.iter().enumerate() {
            if j!=0 {out.push(',');}
            write!(&mut out,r#""{}""#,id.to_hex()).map_err(|_|"skill report serialization")?;
            if out.len()>MAX_JSON-2 {return Err("skill report byte budget");}
        }
        write!(&mut out,r#"],"skill_confidence_ppm":{},"min_supporting_books":{},"depth":{}}}"#,s.skill_confidence_ppm,s.min_supporting_books,s.depth).map_err(|_|"skill report serialization")?;
        if out.len()>MAX_JSON-2 {return Err("skill report byte budget");}
    }
    out.push_str("]}");
    if out.len()>MAX_JSON {return Err("skill report byte budget");}
    Ok(out)
}
#[cfg(test)]
#[test]
fn governed_skill_json_contract() {
    use crate::kernel::evidence::{skill_synthesis::tests::fixture,experience_distillation::ExperienceVerdict};
    let (e,p)=fixture(1,ExperienceVerdict::Distilled);
    let out=governed_skill_library_json(&[e],&[p]).unwrap();
    let j=crate::json::Json::parse(&out).unwrap();
    assert_eq!(j.get_bool("automatic_learning"),Some(false));
    assert_eq!(j.get_bool("skill_execution"),Some(false));
    assert!(j.get("teacher_calibrations").is_some() && j.get("skills").is_some());
    assert!(out.contains(r#""reliability_ppm":400000"#));
    assert!(out.contains(r#""skill_confidence_ppm":200000"#));
}

pub(crate) fn discovery_and_capability_report_json(graph:&TypedGraph,skills:&[crate::kernel::evidence::skill_synthesis::DistilledSkill],
    available:&[crate::kernel::evidence::identity::EvidenceIdentity],blocked:&[crate::kernel::evidence::identity::EvidenceIdentity])->Result<String,&'static str>{
    use std::fmt::Write;
    use crate::kernel::evidence::skill_composition::{compose_skills_forward,discover_cross_book_bridges};
    const CAP:usize=256*1024;
    let mut denied=blocked.to_vec();
    for r in graph.analyze_reasoning_chains()? {if r.status!=typed_synthesis::ClaimStatus::Uncontested && !denied.contains(&r.step.claim_id){denied.push(r.step.claim_id);}}
    let capabilities=compose_skills_forward(skills,available,&denied)?;
    let discoveries=discover_cross_book_bridges(graph,MAX_SOURCES)?;
    let mut out=String::from(r#"{"automatic_learning":false,"skill_execution":false,"capabilities":["#);
    for (i,c) in capabilities.iter().enumerate(){
        if i!=0{out.push(',');}
        let ids=|v:&[crate::kernel::evidence::identity::EvidenceIdentity]|v.iter().map(|x|format!(r#""{}""#,x.to_hex())).collect::<Vec<_>>().join(",");
        write!(&mut out,r#"{{"capability_id":"{}","target_claim":"{}","ordered_skill_ids":[{}],"initial_premises":[{}],"chain_depth":{},"composed_confidence_ppm":{}}}"#,c.capability_id.to_hex(),c.target_claim.to_hex(),ids(&c.ordered_skill_ids),ids(&c.initial_premises),c.chain_depth,c.composed_confidence_ppm).map_err(|_|"composition serialization")?;
        if out.len()>CAP-2{return Err("composition report budget");}
    }
    out.push_str(r#"],"discoveries":["#);
    for (i,r) in discoveries.iter().enumerate(){
        if i!=0{out.push(',');}
        write!(&mut out,r#"{{"discovery_id":"{}","book_a":{},"book_b":{},"evidence_a":"{}","evidence_b":"{}","claim_a":"{}","claim_b":"{}","similarity_billionths":{},"discovery_score_ppm":{},"status":"hypothesis_pending_approval"}}"#,r.discovery_id.to_hex(),crate::json::json_string(&r.book_a),crate::json::json_string(&r.book_b),r.evidence_a.to_hex(),r.evidence_b.to_hex(),r.claim_a.to_hex(),r.claim_b.to_hex(),r.similarity_billionths,r.discovery_score_ppm).map_err(|_|"discovery serialization")?;
        if out.len()>CAP-2{return Err("discovery report budget");}
    }
    out.push_str("]}");if out.len()>CAP{return Err("discovery report budget");}Ok(out)
}
#[cfg(test)]
#[test]
fn discovery_capability_json_contract(){
    let digest="a".repeat(64);
    let g=typed_synthesis::synthesize("b",&"b".repeat(64),"a",&digest,vec![typed_synthesis::Source{chunk:"c".into(),digest:digest.clone(),vector:1f32.to_le_bytes().to_vec(),dim:1,model:"m".into(),version:"1".into(),exact_answer:true}]).unwrap();
    let out=discovery_and_capability_report_json(&g,&[],&[],&[]).unwrap();
    let j=crate::json::Json::parse(&out).unwrap();
    assert_eq!(j.get_bool("automatic_learning"),Some(false));assert_eq!(j.get_bool("skill_execution"),Some(false));
    assert!(j.get("capabilities").is_some()&&j.get("discoveries").is_some());
}

pub(crate) fn persisted_governed_skill_library_json(db:&crate::mysql::Mysql)->Result<String,&'static str>{
    use std::fmt::Write;
    let calibrations=db.load_teacher_calibrations().map_err(|_|"calibration load failed")?;
    let skills=db.load_governed_skills(true).map_err(|_|"skill load failed")?;
    let states=db.load_skill_lifecycle().map_err(|_|"lifecycle load failed")?;
    let mut out=serialize_skill_library(&calibrations,&skills)?;
    out.pop();out.push_str(",\"lifecycle\":[");
    for (i,s) in states.iter().enumerate(){
        if i!=0{out.push(',');}
        let books=s.source_books.iter().map(|b|crate::json::json_string(b)).collect::<Vec<_>>().join(",");
        write!(&mut out,r#"{{"skill_id":"{}","lifecycle_state":{},"source_books":[{}],"runtime_success_count":{},"runtime_failure_count":{}}}"#,s.skill_id,crate::json::json_string(&s.lifecycle_state),books,s.runtime_success_count,s.runtime_failure_count).map_err(|_|"lifecycle report serialization")?;
        if out.len()>256*1024-2{return Err("persisted skill report byte budget");}
    }
    out.push_str("],\"audit_events\":[");
    let events=db.load_recent_skill_audit().map_err(|_|"audit load failed")?;
    let mut emitted=0usize;
    for (id,skill,kind,old,new,old_score,new_score,reason,created) in &events{
        let q=crate::json::json_string;
        let row=format!(r#"{{"event_id":"{}","skill_id":{},"event_type":{},"prev_state":{},"next_state":{},"prev_confidence_ppm":{},"next_confidence_ppm":{},"reason":{},"created_at":{}}}"#,id,q(skill),q(kind),old.as_ref().map(|s|q(s)).unwrap_or_else(||"null".into()),q(new),old_score.map(|v|v.to_string()).unwrap_or_else(||"null".into()),new_score,q(reason),q(created));
        if out.len()+row.len()+80>256*1024{break;}
        if emitted>0{out.push(',');}out.push_str(&row);emitted+=1;
    }
    write!(&mut out,"],\"audit_events_truncated\":{}}}",emitted<events.len()||events.len()==64).map_err(|_|"audit serialization")?;
    if out.len()>256*1024{return Err("persisted skill report byte budget");}
    Ok(out)
}
