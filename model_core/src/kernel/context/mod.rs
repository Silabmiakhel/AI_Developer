use crate::json::Json;
use std::collections::HashSet;
use std::fmt::Write;
use std::sync::atomic::{AtomicU64,Ordering::Relaxed};
static PACKETS:AtomicU64=AtomicU64::new(0);
static BYTES:AtomicU64=AtomicU64::new(0);
static DUPLICATE_BYTES:AtomicU64=AtomicU64::new(0);
pub struct Packet {pub text:String,pub allowed:Vec<usize>}
pub fn assemble(sources:&[Json])->Packet {
    assemble_bounded(sources,usize::MAX)
}
pub fn assemble_bounded(sources:&[Json],budget:usize)->Packet{
    let mut text=String::new();
    let mut allowed=Vec::with_capacity(sources.len());
    let mut seen=HashSet::new();
    let mut duplicates=0u64;
    for (i,src) in sources.iter().enumerate(){
        let body=src.get_str("text").unwrap_or("").trim();
        if body.is_empty(){continue;}
        if !seen.insert(body){duplicates=duplicates.saturating_add(body.len() as u64);}
        let idx=i+1;
        let start=text.len();
        let title=src.get_str("title").unwrap_or("Unknown source");
        if !text.is_empty(){text.push_str("\n\n");}
        let _=write!(text,"[{}] {}",idx,title);
        let mut sep=" (";
        for key in ["chapter","heading"]{
            if let Some(s)=src.get_str(key).map(str::trim).filter(|s|!s.is_empty()){
                text.push_str(sep);text.push_str(s);sep=", ";
            }
        }
        if let Some(p)=src.get_u64("page_number").filter(|p|*p>0){let _=write!(text,"{}p.{}",sep,p);sep=", ";}
        if sep==", "{text.push(')');}
        text.push('\n');
        if text.len()>=budget{text.truncate(start);break;}
        let mut end=body.len().min(budget-text.len());
        while !body.is_char_boundary(end){end-=1;}
        if end==0||body[..end].trim().is_empty(){text.truncate(start);break;}
        text.push_str(&body[..end]);allowed.push(idx);
        if end<body.len(){break;}
    }
    PACKETS.fetch_add(1,Relaxed);BYTES.fetch_add(text.len() as u64,Relaxed);DUPLICATE_BYTES.fetch_add(duplicates,Relaxed);
    Packet{text,allowed}
}
pub fn status_json()->String{
    format!("{{\"packets\":{},\"context_bytes\":{},\"duplicate_body_bytes\":{},\"dedup_active\":false,\"kv_cache_managed\":false}}",PACKETS.load(Relaxed),BYTES.load(Relaxed),DUPLICATE_BYTES.load(Relaxed))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test] fn preserves_citations_and_duplicate_provenance(){
        let s=Json::parse(r#"[{"title":"A","text":" same ","page_number":2},{"text":" "},{"title":"B","text":"same"}]"#).unwrap();
        let p=assemble(s.as_array().unwrap());
        assert_eq!(p.allowed,vec![1,3]);
        assert_eq!(p.text,"[1] A (p.2)\nsame\n\n[3] B\nsame");
        assert!(assemble(&[]).text.is_empty());
    }
}

#[test]
fn opt15_1_utf8_bounded_context(){
    let sources=Json::parse(r#"[{"title":"A","text":"سلام دنیا"},{"title":"B","text":"second"}]"#).unwrap();
    let p=assemble_bounded(sources.as_array().unwrap(),10);
    assert!(p.text.len()<=10);assert_eq!(p.allowed,vec![1]);assert!(p.text.ends_with("سل"));
    let p=assemble_bounded(sources.as_array().unwrap(),5);assert!(p.text.is_empty());assert!(p.allowed.is_empty());
}
