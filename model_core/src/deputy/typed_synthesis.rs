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
        let json=crate::json::Json::parse(&super::super::settings_json()).unwrap();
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
    let json=crate::json::Json::parse(&super::settings_json()).unwrap();
    assert_eq!(json.get("settings").unwrap().get_bool("automatic_learning"),Some(false));
}

pub(crate) fn run_typed_synthesis_cycle(db:&crate::mysql::Mysql,approval:&CycleApproval,
    selections:&[(&str,&str)],threshold_ppm:u32)->Result<String,&'static str> {
    super::validate_kb_selections(selections)?;
    let graph=if selections.len()==1 && threshold_ppm==typed_synthesis::DEFAULT_THRESHOLD_PPM {
        synthesize_kb_claim(db,approval,selections[0].0,selections[0].1)?
    } else { synthesize_kb_multi_claim(db,approval,selections,threshold_ppm,&[])? };
    typed_synthesis_report_json(&graph)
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
    out.push_str("]}");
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
