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
