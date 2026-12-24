#[path="../json.rs"] mod json;
#[path="../faiss.rs"] mod faiss;
use json::Json;
use faiss::FaissStore;
use std::{io::{Read,Write},net::TcpStream,time::{Duration,Instant}};
const LANG:[&str;5]=["fa","fa-AF","ar","ps","en"];
const GROUPS:[[&str;5];6]=[
["چگونه رمز عبور حساب را تغییر دهم؟","چطور پسورد حساب خود را تبدیل کنم؟","كيف أغير كلمة مرور حسابي؟","د خپل حساب پټنوم څنګه بدل کړم؟","How do I change my account password?"],
["چگونه رمز عبور فراموش‌شده را بازیابی کنم؟","چطور پسورد فراموش شده را دوباره به دست بیاورم؟","كيف أستعيد كلمة المرور المنسية؟","هېر شوی پټنوم څنګه بېرته ترلاسه کړم؟","How do I recover a forgotten password?"],
["چگونه یک فایل را حذف کنم؟","چطور یک فایل را پاک کنم؟","كيف أحذف ملفا؟","څنګه یو فایل ړنګ کړم؟","How do I delete a file?"],
["چگونه فایل حذف‌شده را بازیابی کنم؟","چطور فایل پاک شده را دوباره پیدا کنم؟","كيف أستعيد ملفا محذوفا؟","ړنګ شوی فایل څنګه بېرته ترلاسه کړم؟","How do I restore a deleted file?"],
["چگونه ساعت سیستم را تنظیم کنم؟","چطور ساعت کمپیوتر را تنظیم کنم؟","كيف أضبط ساعة النظام؟","د کمپیوټر ساعت څنګه تنظیم کړم؟","How do I set the system clock?"],
["چگونه زبان سیستم را تغییر دهم؟","چطور زبان کمپیوتر را تبدیل کنم؟","كيف أغير لغة النظام؟","د کمپیوټر ژبه څنګه بدله کړم؟","How do I change the system language?"]];
const UNKNOWN:[&str;5]=["چگونه رمز عبور را بدون تغییر مشاهده کنم؟","چطور پسورد را بدون تبدیل ببینم؟","كيف أعرض كلمة المرور دون تغييرها؟","پټنوم له بدلولو پرته څنګه وګورم؟","How do I view a password without changing it?"];
fn quote(s:&str)->String { format!("\"{}\"",s.replace('\\',"\\\\").replace('"',"\\\"").replace('\n',"\\n").replace('\r',"\\r")) }
fn embed(model:&str,texts:&[&str])->Result<Vec<Vec<f32>>,String>{
 let body=format!("{{\"model\":{},\"input\":[{}]}}",quote(model),texts.iter().map(|s|quote(s)).collect::<Vec<_>>().join(","));
 let mut s=TcpStream::connect("127.0.0.1:8095").map_err(|e|e.to_string())?;
 s.set_read_timeout(Some(Duration::from_secs(180))).map_err(|e|e.to_string())?;
 s.write_all(format!("POST /embed HTTP/1.1\r\nHost: 127.0.0.1:8095\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).as_bytes()).map_err(|e|e.to_string())?;
 let mut raw=String::new();s.read_to_string(&mut raw).map_err(|e|e.to_string())?;
 let (head,body)=raw.split_once("\r\n\r\n").ok_or("invalid HTTP")?;
 if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200"){return Err("embedding request failed".into());}
 let root=Json::parse(body).ok_or("invalid JSON")?;
 let mut out=Vec::new();
 for row in root.get_array("vectors").ok_or("missing vectors")? {
 let mut v:Vec<f32>=row.as_array().ok_or("invalid vector")?.iter().map(|x|x.as_f64().map(|x|x as f32).ok_or("invalid number")).collect::<Result<_,_>>()?;
 let norm=v.iter().map(|x|(*x as f64).powi(2)).sum::<f64>().sqrt();
 if !norm.is_finite()||norm==0. {return Err("invalid norm".into());} for x in &mut v {*x=(*x as f64/norm) as f32;} out.push(v);
 }
 if out.len()!=texts.len(){return Err("embedding count mismatch".into());} Ok(out)
}
fn main()->Result<(),String>{
 let model=std::env::var("MADAR_FAST_AQ_EMBEDDING_MODEL").map_err(|_|"embedding model required")?;
 let version=std::env::var("MADAR_FAST_AQ_EMBEDDING_VERSION").map_err(|_|"model version required")?;
 eprintln!("Model version: {version}; synthetic multilingual smoke benchmark");
 let mut all=Vec::new();for g in GROUPS {all.extend(g);} all.extend(UNKNOWN);
 let mut vectors=Vec::new();for batch in all.chunks(8){vectors.extend(embed(&model,batch)?);}
 let dim=vectors.first().ok_or("no vectors")?.len();
 if dim==0||vectors.iter().any(|v|v.len()!=dim){return Err("dimension mismatch".into());}
 println!("query_language,corpus_language,positive_count,recall_at_1,accepted_correct,accepted_wrong,false_accept_unknown,mean_search_us");
 for ql in 0..5 {for cl in 0..5 {if ql==cl{continue;}
 let mut index=FaissStore::new(dim)?;
 for g in 0..GROUPS.len(){index.add(&vectors[g*5+cl],&[g.to_string()])?;}
 let(mut correct,mut accepted,mut wrong,mut unknown,mut elapsed)=(0,0,0,0,0.);
 for g in 0..=GROUPS.len(){
 let q=&vectors[g*5+ql];let start=Instant::now();let hits=index.search(q,2)?;elapsed+=start.elapsed().as_secs_f64()*1e6;
 let (id,d)=hits.first().ok_or("empty results")?;
 let pass=*d<=0.20 && hits.get(1).map(|(_,next)|*next-*d>=0.10).unwrap_or(false);
 if g==GROUPS.len(){if pass{unknown+=1;}}else{let matched=id==&g.to_string();if matched{correct+=1;}if pass{if matched{accepted+=1;}else{wrong+=1;}}}
 }
 println!("{},{},{},{:.4},{},{},{},{:.3}",LANG[ql],LANG[cl],GROUPS.len(),correct as f64/GROUPS.len() as f64,accepted,wrong,unknown,elapsed/(GROUPS.len()+1) as f64);
 }}
 Ok(())
}
