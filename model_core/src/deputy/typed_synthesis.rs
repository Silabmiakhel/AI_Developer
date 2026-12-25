//! Explicit internal typed synthesis; no policy publication or training.
use super::CycleApproval;
use crate::kernel::evidence::typed_synthesis::{self,TypedGraph};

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
