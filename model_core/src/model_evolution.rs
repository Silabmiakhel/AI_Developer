//! Governed Qwen adaptation infrastructure. No training execution or chat routing.
//! This module owns the pure decisions (idle gate, promotion, dataset shaping);
//! MySQL persistence lives in `mysql.rs` and HTTP exposure in `main.rs`.
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub(crate) const DEFAULT_BASE_MODEL:&str="Qwen/Qwen3.5-9B";
pub(crate) const SMALL_BASE_MODEL:&str="Qwen/Qwen3.5-4B";
/// Stronger options if GPU allows (owner instruction; selectable via the
/// `evolution.base_model` KV setting — registry validation already requires
/// the `Qwen/` prefix). Identifiers only; nothing is downloaded implicitly.
pub(crate) const STRONG_BASE_MODEL:&str="Qwen/Qwen3.5-27B";
pub(crate) const MOE_BASE_MODEL:&str="Qwen/Qwen4-35B-A3B";
#[derive(Clone,Debug)]
pub(crate) struct IdleEvolutionConfig{
    pub enabled:bool,pub min_idle_secs:u64,pub max_gpu_mem_used_mb:u64,
    pub safetensors_dir:String,pub gguf_dir:String,
    pub nightly_lora_rank:u32,pub nightly_lora_alpha:u32,
    pub nightly_min_samples:u64,pub weekly_min_samples:u64,
    pub weekly_interval_secs:u64,pub base_model:String,
    /// Per-track target language mixes (master plan section 33): independent
    /// weekly/nightly targets, persisted in MySQL KV, validated here in Rust.
    /// Absent keys mean the reconciled equal-thirds default (D1).
    pub weekly_lang_mix:LanguageMix,pub nightly_lang_mix:LanguageMix,
}
impl Default for IdleEvolutionConfig{
    fn default()->Self{Self{enabled:false,min_idle_secs:900,max_gpu_mem_used_mb:1000,
        safetensors_dir:"model_evolution/safetensors".into(),gguf_dir:"model_evolution/gguf".into(),
        nightly_lora_rank:16,nightly_lora_alpha:32,nightly_min_samples:32,weekly_min_samples:128,
        weekly_interval_secs:604800,base_model:DEFAULT_BASE_MODEL.into(),
        weekly_lang_mix:LanguageMix::default(),nightly_lang_mix:LanguageMix::default()}}
}
impl IdleEvolutionConfig{
    /// Load the idle-gate configuration from `knowledge_settings` KV pairs
    /// (`evolution.*` keys). Any unparsable value is an error: the caller must
    /// fail closed (disabled) rather than silently run with wrong thresholds.
    pub(crate) fn from_kv(kv:&BTreeMap<String,String>)->Result<Self,String>{
        let mut c=Self::default();
        let get=|k:&str|kv.get(k).map(|v|v.trim());
        if let Some(v)=get("evolution.enabled"){
            c.enabled=matches!(v,"1"|"true"|"TRUE"|"True");
            if !c.enabled&&!matches!(v,"0"|"false"|"FALSE"|"False"){return Err("invalid evolution.enabled".into());}
        }
        let num=|k:&str,cur:u64|->Result<u64,String>{
            match get(k){None=>Ok(cur),Some(v)=>v.parse::<u64>().map_err(|_|format!("invalid {k}"))}
        };
        c.min_idle_secs=num("evolution.min_idle_secs",c.min_idle_secs)?;
        c.max_gpu_mem_used_mb=num("evolution.max_gpu_mem_used_mb",c.max_gpu_mem_used_mb)?;
        let lora_rank=num("evolution.nightly_lora_rank",u64::from(c.nightly_lora_rank))?;
        let lora_alpha=num("evolution.nightly_lora_alpha",u64::from(c.nightly_lora_alpha))?;
        if lora_rank>u64::from(u32::MAX)||lora_alpha>u64::from(u32::MAX){return Err("invalid nightly LoRA settings".into());}
        c.nightly_lora_rank=lora_rank as u32;
        c.nightly_lora_alpha=lora_alpha as u32;
        c.nightly_min_samples=num("evolution.nightly_min_samples",c.nightly_min_samples)?;
        c.weekly_min_samples=num("evolution.weekly_min_samples",c.weekly_min_samples)?;
        c.weekly_interval_secs=num("evolution.weekly_interval_secs",c.weekly_interval_secs)?;
        // Per-track language targets (master plan section 33). All three ppm
        // keys for a track must be present together and sum to 1,000,000;
        // anything else is a hard error (fail closed), never a silent default.
        let track_mix=|track:&str|->Result<LanguageMix,String>{
            let fa=get(&format!("evolution.{track}.lang_fa_af_ppm"));
            let en=get(&format!("evolution.{track}.lang_en_ppm"));
            let ar=get(&format!("evolution.{track}.lang_ar_ppm"));
            if fa.is_none()&&en.is_none()&&ar.is_none(){return Ok(LanguageMix::default());}
            let (fa,en,ar)=match (fa,en,ar){
                (Some(fa),Some(en),Some(ar))=>(fa,en,ar),
                _=>return Err(format!("incomplete language target for {track}")),
            };
            let parse=|v:&str|v.parse::<u32>().map_err(|_|format!("invalid language target for {track}"));
            let mix=LanguageMix{fa_af_ppm:parse(fa)?,en_ppm:parse(en)?,ar_ppm:parse(ar)?};
            if !mix.validate(){return Err(format!("language target for {track} must sum to 1000000 ppm"));}
            Ok(mix)
        };
        c.weekly_lang_mix=track_mix("weekly_books")?;
        c.nightly_lang_mix=track_mix("nightly_experience")?;
        let text=|k:&str,cur:&str|->Result<String,String>{
            match get(k){None=>Ok(cur.to_owned()),Some(v)=>{
                if v.is_empty()||v.chars().count()>1000||v.chars().any(char::is_control){Err(format!("invalid {k}"))}else{Ok(v.to_owned())}
            }}
        };
        c.safetensors_dir=text("evolution.safetensors_dir",&c.safetensors_dir)?;
        c.gguf_dir=text("evolution.gguf_dir",&c.gguf_dir)?;
        c.base_model=text("evolution.base_model",&c.base_model)?;
        if c.nightly_lora_rank==0||c.nightly_lora_rank>4096||c.nightly_lora_alpha==0||c.nightly_lora_alpha>16384{
            return Err("invalid nightly LoRA settings".into());
        }
        Ok(c)
    }
    pub(crate) fn lang_mix(&self,track:Track)->LanguageMix{
        match track{Track::WeeklyBooks=>self.weekly_lang_mix,Track::NightlyExperience=>self.nightly_lang_mix}
    }
    pub(crate) fn json(&self)->String{
        format!("{{\"enabled\":{},\"min_idle_secs\":{},\"max_gpu_mem_used_mb\":{},\"safetensors_dir\":{},\"gguf_dir\":{},\"nightly_lora_rank\":{},\"nightly_lora_alpha\":{},\"nightly_min_samples\":{},\"weekly_min_samples\":{},\"weekly_interval_secs\":{},\"base_model\":{},\"weekly_lang_mix\":{},\"nightly_lang_mix\":{}}}",
            self.enabled,self.min_idle_secs,self.max_gpu_mem_used_mb,crate::json::json_string(&self.safetensors_dir),crate::json::json_string(&self.gguf_dir),
            self.nightly_lora_rank,self.nightly_lora_alpha,self.nightly_min_samples,self.weekly_min_samples,self.weekly_interval_secs,crate::json::json_string(&self.base_model),
            self.weekly_lang_mix.json(),self.nightly_lang_mix.json())
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Track{WeeklyBooks,NightlyExperience}
impl Track{
    pub(crate) fn label(self)->&'static str{match self{Self::WeeklyBooks=>"weekly_books",Self::NightlyExperience=>"nightly_experience"}}
    pub(crate) fn from_label(s:&str)->Option<Self>{match s{"weekly_books"=>Some(Self::WeeklyBooks),"nightly_experience"=>Some(Self::NightlyExperience),_=>None}}
}
pub(crate) fn can_start_gpu_training(c:&IdleEvolutionConfig,track:Track,active_chats:u64,idle_secs:u64,new_samples:u64,gpu_mem_used_mb:Option<u64>)->bool{
    let minimum=match track{Track::WeeklyBooks=>c.weekly_min_samples,Track::NightlyExperience=>c.nightly_min_samples};
    c.enabled&&active_chats==0&&c.min_idle_secs>0&&idle_secs>=c.min_idle_secs&&minimum>0&&new_samples>=minimum&&gpu_mem_used_mb.is_some_and(|used|used<c.max_gpu_mem_used_mb)
}
/// Live inputs of the idle gate, measured by the core (scheduler + GPU probe +
/// DB sample counter) and rendered as a read-only status for the panel.
#[derive(Clone,Copy,Debug)]
pub(crate) struct EvolutionGateInputs{
    pub active_chats:u64,pub idle_secs:u64,pub last_activity_unix:u64,
    pub new_samples:u64,pub gpu_mem_used_mb:Option<u64>,pub gpu_mem_total_mb:Option<u64>,
}
#[derive(Clone,Debug)]
pub(crate) struct EvolutionGateStatus{
    pub track:Track,pub allowed:bool,pub reasons:Vec<&'static str>,pub minimum_samples:u64,
    pub inputs:EvolutionGateInputs,
}
pub(crate) fn evaluate_gate(c:&IdleEvolutionConfig,track:Track,inputs:EvolutionGateInputs)->EvolutionGateStatus{
    let minimum=match track{Track::WeeklyBooks=>c.weekly_min_samples,Track::NightlyExperience=>c.nightly_min_samples};
    let mut reasons=Vec::new();
    if !c.enabled{reasons.push("evolution_disabled");}
    if inputs.active_chats>0{reasons.push("active_chats");}
    if c.min_idle_secs==0||inputs.idle_secs<c.min_idle_secs{reasons.push("not_idle_long_enough");}
    if minimum==0||inputs.new_samples<minimum{reasons.push("not_enough_new_samples");}
    match inputs.gpu_mem_used_mb{
        None=>reasons.push("gpu_telemetry_unavailable"),
        Some(used) if used>=c.max_gpu_mem_used_mb=>reasons.push("gpu_busy"),
        _=>{}
    }
    let allowed=reasons.is_empty();
    EvolutionGateStatus{track,allowed,reasons,minimum_samples:minimum,inputs}
}
impl EvolutionGateStatus{
    pub(crate) fn json(&self)->String{
        let gpu_used=self.inputs.gpu_mem_used_mb.map(|v|v.to_string()).unwrap_or_else(||"null".into());
        let gpu_total=self.inputs.gpu_mem_total_mb.map(|v|v.to_string()).unwrap_or_else(||"null".into());
        let reasons=self.reasons.iter().map(|r|crate::json::json_string(r)).collect::<Vec<_>>().join(",");
        format!("{{\"track\":{},\"allowed\":{},\"reasons\":[{}],\"minimum_samples\":{},\"active_chats\":{},\"idle_secs\":{},\"last_activity_unix\":{},\"new_samples\":{},\"gpu_mem_used_mb\":{},\"gpu_mem_total_mb\":{}}}",
            crate::json::json_string(self.track.label()),self.allowed,reasons,self.minimum_samples,
            self.inputs.active_chats,self.inputs.idle_secs,self.inputs.last_activity_unix,self.inputs.new_samples,gpu_used,gpu_total)
    }
}
pub(crate) fn build_madar_version_tag(seq:u32,yyyymmdd:&str)->Result<String,&'static str>{
    if !(1..=999).contains(&seq)||yyyymmdd.len()!=8||!yyyymmdd.bytes().all(|b|b.is_ascii_digit()){return Err("invalid version sequence or date");}
    let y=yyyymmdd[..4].parse::<u32>().unwrap();let m=yyyymmdd[4..6].parse::<u32>().unwrap();let d=yyyymmdd[6..].parse::<u32>().unwrap();
    let leap=y%4==0&&(y%100!=0||y%400==0);
    let days=match m{1|3|5|7|8|10|12=>31,4|6|9|11=>30,2 if leap=>29,2=>28,_=>0};
    if y==0||d==0||d>days{return Err("invalid calendar date");}
    Ok(format!("madar-v{:03}-{}",seq,yyyymmdd))
}
/// UTC calendar date (YYYYMMDD) for a Unix timestamp, via Howard Hinnant's
/// civil-from-days algorithm. Used for export job-directory naming; no
/// calendar dependency is added to the core for this.
pub(crate) fn yyyymmdd_from_unix(secs:u64)->String{
    let days=(secs/86400) as i64;
    let z=days+719468;
    let era=if z>=0{z}else{z-146096}/146097;
    let doe=z-era*146097;
    let yoe=(doe-doe/1460+doe/36524-doe/146096)/365;
    let y=yoe+era*400;
    let doy=doe-(365*yoe+yoe/4-yoe/100);
    let mp=(5*doy+2)/153;
    let d=doy-(153*mp+2)/5+1;
    let m=if mp<10{mp+3}else{mp-9};
    let y=if m<=2{y+1}else{y};
    format!("{y:04}{m:02}{d:02}")
}
pub(crate) fn valid_version_tag(tag:&str)->bool{
    if tag.len()!=19||!tag.is_ascii()||!tag.starts_with("madar-v")||&tag[10..11]!="-" {return false;}
    tag[7..10].parse::<u32>().ok().and_then(|n|build_madar_version_tag(n,&tag[11..]).ok()).as_deref()==Some(tag)
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) struct LanguageMix{pub fa_af_ppm:u32,pub en_ppm:u32,pub ar_ppm:u32}
/// Reconciled decision D1 (RULE-MADAR-LLM-V2-001 section 7): equal thirds govern;
/// the attachment's 50/35/15 mix is superseded by the owner's supplementary order.
impl Default for LanguageMix{fn default()->Self{Self{fa_af_ppm:333334,en_ppm:333333,ar_ppm:333333}}}
impl LanguageMix{
    pub(crate) fn validate(self)->bool{u64::from(self.fa_af_ppm)+u64::from(self.en_ppm)+u64::from(self.ar_ppm)==1_000_000}
    pub(crate) fn json(self)->String{format!("{{\"fa-AF\":{},\"en\":{},\"ar\":{}}}",self.fa_af_ppm,self.en_ppm,self.ar_ppm)}
    /// Actual distribution of an exported dataset, locked into the registry at
    /// registration time (Step 2, R5). Returns None when any sample is in the
    /// `unknown` bucket or the counts are empty — an unclassified dataset must
    /// not be registered with an invented three-language mix.
    pub(crate) fn from_counts(languages:&BTreeMap<String,usize>)->Option<Self>{
        if languages.get("unknown").copied().unwrap_or(0)>0{return None;}
        let total:u64=languages.values().map(|&n|n as u64).sum();
        if total==0{return None;}
        let ppm=|k:&str|((*languages.get(k).copied().unwrap_or(0) as u64)*1_000_000/total) as u32;
        let mut mix=Self{fa_af_ppm:ppm("fa-AF"),en_ppm:ppm("en"),ar_ppm:ppm("ar")};
        // Rounding remainder goes to fa-AF, matching the equal-thirds default.
        let used=u64::from(mix.fa_af_ppm)+u64::from(mix.en_ppm)+u64::from(mix.ar_ppm);
        mix.fa_af_ppm+=(1_000_000-used) as u32;
        if mix.validate(){Some(mix)}else{None}
    }
}
/// SHA-256 of in-memory bytes as lowercase hex (artifact/dataset digests).
pub(crate) fn sha256_hex(bytes:&[u8])->String{
    let digest=Sha256::digest(bytes);
    digest.iter().map(|b|format!("{b:02x}")).collect()
}
pub(crate) fn is_sha256_hex(s:&str)->bool{
    s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))
}
/// Streamed SHA-256 of a file (never loads a multi-GB artifact into memory).
pub(crate) fn sha256_file_hex(path:&Path)->Result<String,String>{
    let mut file=std::fs::File::open(path).map_err(|e|format!("open artifact {}: {e}",path.display()))?;
    let mut hasher=Sha256::new();
    let mut buf=[0u8;1024*1024];
    loop{
        let n=file.read(&mut buf).map_err(|e|format!("read artifact {}: {e}",path.display()))?;
        if n==0{break;}
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b|format!("{b:02x}")).collect())
}
/// Verify artifact existence, exact byte size and SHA-256 before registration
/// or promotion (Step 2, R2). Any mismatch is a hard failure.
pub(crate) fn verify_artifact_file(path:&Path,expected_sha256:&str,expected_bytes:u64)->Result<(),String>{
    let meta=std::fs::metadata(path).map_err(|e|format!("artifact {} unavailable: {e}",path.display()))?;
    if !meta.is_file(){return Err(format!("artifact {} is not a regular file",path.display()));}
    if meta.len()!=expected_bytes{return Err(format!("artifact {} size mismatch: {} != {}",path.display(),meta.len(),expected_bytes));}
    let actual=sha256_file_hex(path)?;
    if actual!=expected_sha256{return Err(format!("artifact {} sha256 mismatch",path.display()));}
    Ok(())
}
/// Next free madar-vNNN sequence (Step 2, R6). Scans existing registry tags, finds
/// the max numeric sequence and returns max+1; dates do not reset the sequence.
/// Returns None when the sequence is exhausted (>999).
pub(crate) fn next_version_seq(tags:&[String])->Option<u32>{
    let mut max=0u32;
    for t in tags{
        if valid_version_tag(t){
            if let Ok(n)=t[7..10].parse::<u32>(){ max=max.max(n); }
        }
    }
    let next=max.checked_add(1)?;
    if next>999 { None } else { Some(next) }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) struct QualityScores{pub eval:u32,pub reasoning:u32}
impl QualityScores{pub(crate) fn valid(self)->bool{self.eval<=1_000_000&&self.reasoning<=1_000_000}}
/// Per-language scores (ppm) recorded with every evaluation (Step 2, R3):
/// two global numbers alone cannot prove the equal-thirds language gate.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) struct LanguageScores{pub fa_af_ppm:u32,pub en_ppm:u32,pub ar_ppm:u32}
impl LanguageScores{
    pub(crate) fn valid(self)->bool{self.fa_af_ppm<=1_000_000&&self.en_ppm<=1_000_000&&self.ar_ppm<=1_000_000}
}
/// One recorded evaluation: global scores + per-language scores + who ran it
/// and on exactly which fixed eval set (digest). Caller-supplied numbers
/// without this provenance are not accepted into the registry.
#[derive(Clone,Debug)]
pub(crate) struct ModelEvaluation{
    pub scores:QualityScores,
    pub eval_by_lang:LanguageScores,
    pub reasoning_by_lang:LanguageScores,
    pub evaluator_id:String,
    pub eval_set_digest:String,
}
impl ModelEvaluation{
    pub(crate) fn valid(&self)->bool{
        self.scores.valid()&&self.eval_by_lang.valid()&&self.reasoning_by_lang.valid()
        &&!self.evaluator_id.trim().is_empty()&&self.evaluator_id.trim()==self.evaluator_id
        &&self.evaluator_id.chars().count()<=191&&!self.evaluator_id.chars().any(char::is_control)
        &&is_sha256_hex(&self.eval_set_digest)
    }
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Promotion{Active,RolledBack}
/// Reconciled decision D2 (RULE-MADAR-LLM-V2-001 section 7): regression of EITHER
/// score by any amount rolls back; the attachment's "total score" wording is
/// interpreted conservatively per-component. Ties may promote.
pub(crate) fn promote_or_rollback(candidate:QualityScores,active:Option<QualityScores>)->Result<Promotion,&'static str>{
    let scored=|global:QualityScores|ScoredEvaluation{global,eval_by_lang:None,reasoning_by_lang:None};
    promote_or_rollback_scores(&scored(candidate),active.map(scored).as_ref())
}
/// Promotion input with optional per-language scores. New evaluations always
/// carry complete per-language scores; legacy rows may not, in which case the
/// gate transparently falls back to the two global scores for that pair.
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) struct ScoredEvaluation{
    pub global:QualityScores,pub eval_by_lang:Option<LanguageScores>,pub reasoning_by_lang:Option<LanguageScores>,
}
impl ScoredEvaluation{
    pub(crate) fn valid(self)->bool{
        self.global.valid()
        &&self.eval_by_lang.is_none_or(|s|s.valid())
        &&self.reasoning_by_lang.is_none_or(|s|s.valid())
    }
    pub(crate) fn from_model_evaluation(ev:&ModelEvaluation)->Self{
        Self{global:ev.scores,eval_by_lang:Some(ev.eval_by_lang),reasoning_by_lang:Some(ev.reasoning_by_lang)}
    }
}
/// Independent per-language quality gate (master plan sections 32 and 35):
/// even when both global scores improve, a regression of ANY language's eval
/// or reasoning score by any amount rolls the candidate back, so progress in
/// one language can never hide a decline in another. Ties may promote.
pub(crate) fn promote_or_rollback_scores(candidate:&ScoredEvaluation,active:Option<&ScoredEvaluation>)->Result<Promotion,&'static str>{
    if !candidate.valid()||active.is_some_and(|s|!s.valid()){return Err("invalid quality scores");}
    let regressed=active.is_some_and(|a|{
        candidate.global.eval<a.global.eval||candidate.global.reasoning<a.global.reasoning
        ||matches!((candidate.eval_by_lang,a.eval_by_lang),(Some(c),Some(o)) if c.fa_af_ppm<o.fa_af_ppm||c.en_ppm<o.en_ppm||c.ar_ppm<o.ar_ppm)
        ||matches!((candidate.reasoning_by_lang,a.reasoning_by_lang),(Some(c),Some(o)) if c.fa_af_ppm<o.fa_af_ppm||c.en_ppm<o.en_ppm||c.ar_ppm<o.ar_ppm)
    });
    Ok(if regressed{Promotion::RolledBack}else{Promotion::Active})
}
#[derive(Clone,Debug)]
pub(crate) struct ModelVersion{
    pub version_tag:String,pub track:Track,pub base_model:String,pub parent_version_tag:Option<String>,
    pub weights_path:String,pub gguf_path:String,pub dataset_digest:String,pub sample_count:u64,pub lang_mix:LanguageMix,
    /// Artifact integrity recorded at registration and re-verified at promotion.
    pub weights_sha256:String,pub gguf_sha256:String,pub weights_bytes:u64,pub gguf_bytes:u64,
}
impl ModelVersion{
    pub(crate) fn validate(&self)->bool{
        let field=|s:&str,max:usize|!s.is_empty()&&s.trim()==s&&s.chars().count()<=max&&!s.chars().any(char::is_control);
        valid_version_tag(&self.version_tag)&&self.parent_version_tag.as_ref().is_none_or(|p|valid_version_tag(p)&&p!=&self.version_tag)
        &&field(&self.base_model,191)&&self.base_model.starts_with("Qwen/")
        &&field(&self.weights_path,1000)&&field(&self.gguf_path,1000)
        &&is_sha256_hex(&self.dataset_digest)
        &&is_sha256_hex(&self.weights_sha256)&&is_sha256_hex(&self.gguf_sha256)
        &&self.weights_bytes>0&&self.gguf_bytes>0
        &&self.sample_count>0&&self.lang_mix.validate()
    }
    /// Lock `dataset_digest`/`sample_count`/`lang_mix` to a real export's stats
    /// (Step 2, R5): the registry can no longer claim a mix the dataset did not have.
    pub(crate) fn lock_to_dataset(&mut self,stats:&DatasetStats)->Result<(),String>{
        let mix=LanguageMix::from_counts(&stats.languages)
            .ok_or("dataset has unknown-language samples; classify before registration")?;
        self.dataset_digest=stats.sha256.clone();
        self.sample_count=stats.sample_count as u64;
        self.lang_mix=mix;
        Ok(())
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn opt16_1_quality_gate(){
        let s=QualityScores{eval:800000,reasoning:700000};
        assert_eq!(promote_or_rollback(s,None),Ok(Promotion::Active));
        assert_eq!(promote_or_rollback(s,Some(s)),Ok(Promotion::Active));
        for c in [QualityScores{eval:799999,reasoning:900000},QualityScores{eval:900000,reasoning:699999}]{assert_eq!(promote_or_rollback(c,Some(s)),Ok(Promotion::RolledBack));}
        assert_eq!(promote_or_rollback(QualityScores{eval:900000,reasoning:800000},Some(s)),Ok(Promotion::Active));
        assert!(promote_or_rollback(QualityScores{eval:1000001,reasoning:0},None).is_err());
        // Independent per-language gate: a single-language regression rolls
        // back even when both global scores improve; all-equal may promote.
        let lang=|fa:u32,en:u32,ar:u32|Some(LanguageScores{fa_af_ppm:fa,en_ppm:en,ar_ppm:ar});
        let active_lang=ScoredEvaluation{global:s,eval_by_lang:lang(800000,800000,800000),reasoning_by_lang:lang(700000,700000,700000)};
        let better_global=ScoredEvaluation{global:QualityScores{eval:900000,reasoning:900000},eval_by_lang:lang(900000,900000,799999),reasoning_by_lang:lang(900000,900000,900000)};
        assert_eq!(promote_or_rollback_scores(&better_global,Some(&active_lang)),Ok(Promotion::RolledBack));
        let reasoning_regressed=ScoredEvaluation{global:QualityScores{eval:900000,reasoning:900000},eval_by_lang:lang(900000,900000,900000),reasoning_by_lang:lang(900000,699999,900000)};
        assert_eq!(promote_or_rollback_scores(&reasoning_regressed,Some(&active_lang)),Ok(Promotion::RolledBack));
        assert_eq!(promote_or_rollback_scores(&active_lang,Some(&active_lang)),Ok(Promotion::Active));
        let invalid=ScoredEvaluation{global:s,eval_by_lang:lang(1000001,0,0),reasoning_by_lang:None};
        assert!(promote_or_rollback_scores(&invalid,Some(&active_lang)).is_err());
    }
    #[test]fn yyyymmdd_known_anchors(){
        assert_eq!(yyyymmdd_from_unix(0),"19700101");
        assert_eq!(yyyymmdd_from_unix(1704067200),"20240101");
        assert_eq!(yyyymmdd_from_unix(1767225600),"20260101");
        assert_eq!(yyyymmdd_from_unix(1767225600+86399),"20260101");
        assert_eq!(yyyymmdd_from_unix(1767225600+86400),"20260102");
    }
    #[test]fn opt16_1_idle_gate(){
        let mut c=IdleEvolutionConfig::default();let t=Track::NightlyExperience;
        assert!(!can_start_gpu_training(&c,t,0,900,32,Some(999)));
        c.enabled=true;
        assert!(can_start_gpu_training(&c,t,0,900,32,Some(999)));
        for (ch,idle,n,mem) in [(1,900,32,Some(0)),(0,899,32,Some(0)),(0,900,31,Some(0)),(0,900,32,Some(1000)),(0,900,32,None)]{assert!(!can_start_gpu_training(&c,t,ch,idle,n,mem));}
        assert!(!can_start_gpu_training(&c,Track::WeeklyBooks,0,900,127,Some(0)));
        assert!(can_start_gpu_training(&c,Track::WeeklyBooks,0,900,128,Some(0)));
    }
    #[test]fn step2_seq_config_langmix_and_sha(){
        assert_eq!(next_version_seq(&[]),Some(1));
        assert_eq!(next_version_seq(&["madar-v001-20261225".into(),"madar-v003-20261224".into(),"junk".into()]),Some(4));
        assert_eq!(next_version_seq(&["madar-v999-20261225".into()]),None);
        let mut kv=BTreeMap::new();
        let c=IdleEvolutionConfig::from_kv(&kv).unwrap();
        assert!(!c.enabled&&c.min_idle_secs==900&&c.nightly_min_samples==32);
        kv.insert("evolution.enabled".into(),"1".into());
        kv.insert("evolution.min_idle_secs".into(),"60".into());
        kv.insert("evolution.weekly_min_samples".into(),"200".into());
        let c=IdleEvolutionConfig::from_kv(&kv).unwrap();
        assert!(c.enabled&&c.min_idle_secs==60&&c.weekly_min_samples==200);
        kv.insert("evolution.min_idle_secs".into(),"not-a-number".into());
        assert!(IdleEvolutionConfig::from_kv(&kv).is_err());
        let mut counts=BTreeMap::new();
        counts.insert("fa-AF".to_owned(),1);counts.insert("en".to_owned(),1);counts.insert("ar".to_owned(),1);
        let mix=LanguageMix::from_counts(&counts).unwrap();
        assert!(mix.validate()&&mix.fa_af_ppm==333334);
        counts.insert("unknown".to_owned(),1);
        assert!(LanguageMix::from_counts(&counts).is_none());
        assert_eq!(sha256_hex(b"abc"),"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let groups:Vec<(String,u64)>=(0..20).map(|i|(format!("g{i:02}"),1)).collect();
        let eval=plan_group_split(&groups).unwrap();
        assert_eq!(eval.len(),1);
        assert!(plan_group_split(&[("only".into(),5)]).is_err());
        // Per-track language targets: absent keys keep the equal-thirds
        // default; a complete weekly override parses; a bad sum or a partial
        // key set is a hard error (fail closed).
        let mut lang_kv=BTreeMap::new();
        let defaults=IdleEvolutionConfig::from_kv(&lang_kv).unwrap();
        assert_eq!(defaults.lang_mix(Track::WeeklyBooks),LanguageMix::default());
        lang_kv.insert("evolution.weekly_books.lang_fa_af_ppm".into(),"500000".into());
        lang_kv.insert("evolution.weekly_books.lang_en_ppm".into(),"300000".into());
        lang_kv.insert("evolution.weekly_books.lang_ar_ppm".into(),"200000".into());
        let custom=IdleEvolutionConfig::from_kv(&lang_kv).unwrap();
        assert_eq!(custom.lang_mix(Track::WeeklyBooks),LanguageMix{fa_af_ppm:500000,en_ppm:300000,ar_ppm:200000});
        assert_eq!(custom.lang_mix(Track::NightlyExperience),LanguageMix::default());
        lang_kv.insert("evolution.weekly_books.lang_ar_ppm".into(),"200001".into());
        assert!(IdleEvolutionConfig::from_kv(&lang_kv).is_err());
        lang_kv.remove("evolution.weekly_books.lang_en_ppm");
        assert!(IdleEvolutionConfig::from_kv(&lang_kv).is_err());
    }
    #[test]fn opt16_1_tag_and_language_mix(){
        assert_eq!(build_madar_version_tag(1,"20261225").unwrap(),"madar-v001-20261225");
        assert!(valid_version_tag("madar-v999-20240229"));
        for date in ["20230229","20261301","20260431","00000101","2026122x"]{assert!(build_madar_version_tag(1,date).is_err());}
        assert!(build_madar_version_tag(0,"20261225").is_err());assert!(build_madar_version_tag(1000,"20261225").is_err());
        assert!(LanguageMix::default().validate());assert!(!LanguageMix{fa_af_ppm:u32::MAX,en_ppm:0,ar_ppm:0}.validate());
    }
}

// ---------------------------------------------------------------------------
// Dataset shaping (Steps 2-3): streamed, group-wise split, Rust-side SHA-256.
// Weekly groups are books (no chunk of a book crosses the split); nightly
// groups are questions. Exports are written incrementally so the 200MB-1GB
// preparation phase no longer needs the whole dataset in memory or one
// MySQL SHA2 round-trip per row.
// ---------------------------------------------------------------------------
pub(crate) const DATASET_MAX_ROWS:usize=2_000_000;
pub(crate) const DATASET_MAX_BYTES:usize=2*1024*1024*1024;
#[derive(Debug)]
pub(crate) struct DatasetStats{
    pub sample_count:usize,pub train_count:usize,pub eval_count:usize,
    pub scanned_count:usize,pub reasoning_count:usize,
    pub languages:BTreeMap<String,usize>,pub train_path:PathBuf,pub eval_path:PathBuf,pub sha256:String,
    /// Provenance of the target-ratio selection (master plan section 33):
    /// the per-track target mix, the rotation salt, and how many usable
    /// rows/groups the targeting excluded (never silently dropped).
    pub target_lang_mix:LanguageMix,pub skipped_groups:usize,pub skipped_rows:usize,pub export_salt:u64,
}
#[derive(Clone,Debug)]
pub(crate) struct DatasetInput{
    pub line:String,pub language:String,pub group:String,pub has_reasoning:bool,
}
pub(crate) fn language_bucket(s:&str)->&'static str{
    match s.trim().to_ascii_lowercase().as_str(){
        "fa"|"fa-af"|"fa-ir"|"dari"|"persian"|"farsi"=>"fa-AF",
        "en"|"en-us"|"en-gb"|"english"=>"en",
        "ar"|"arabic"=>"ar",_=>"unknown",
    }
}
/// Reject corrupt text: NUL/control-heavy content and U+FFFD replacement
/// characters (broken UTF-8 evidence) never enter a training file.
fn text_is_usable(t:&str)->bool{
    let mut total=0usize;
    let mut bad=0usize;
    for ch in t.chars(){
        total+=1;
        if ch=='\u{fffd}'{bad+=1;}
        else if ch.is_control()&&!matches!(ch,'\n'|'\r'|'\t'){bad+=1;}
    }
    total>0&&bad*50<=total
}
pub(crate) fn book_line(text:&str)->Option<String>{
    let t=text.trim();if t.chars().count()<50||!text_is_usable(t){return None;}
    Some(format!("{{\"text\":{}}}",crate::json::json_string(t)))
}
pub(crate) fn experience_line(q:&str,a:&str)->Option<String>{
    experience_line_with_reasoning(q,None,a)
}
/// Nightly target format (reconciled D5): question -> reasoning path ->
/// verified answer. Until a reasoning source is connected the reasoning
/// segment is simply absent and the row stays plain Q/A — never labelled
/// as containing reasoning it does not have.
pub(crate) fn experience_line_with_reasoning(q:&str,reasoning:Option<&str>,a:&str)->Option<String>{
    let (q,a)=(q.trim(),a.trim());
    if q.is_empty()||a.is_empty()||!text_is_usable(q)||!text_is_usable(a){return None;}
    let assistant=match reasoning.map(str::trim).filter(|r|!r.is_empty()&&text_is_usable(r)){
        Some(r)=>format!("Reasoning:\n{r}\n\nAnswer:\n{a}"),
        None=>a.to_owned(),
    };
    Some(format!("{{\"messages\":[{{\"role\":\"user\",\"content\":{}}},{{\"role\":\"assistant\",\"content\":{}}}]}}",crate::json::json_string(q),crate::json::json_string(&assistant)))
}
/// Deterministic group-wise 95/5 split plan (Step 3): whole groups go to eval
/// until the ~5% target is reached. `groups` must be sorted by group key.
pub(crate) fn plan_group_split(groups:&[(String,u64)])->Result<HashSet<String>,String>{
    if groups.len()<2{return Err("at least two source groups required for group-wise split".into());}
    let mut total:u64=0;
    for (_,count) in groups{total=total.checked_add(*count).ok_or("dataset size overflow")?;}
    if total<2{return Err("at least two samples required".into());}
    let target=(total/20).max(1);
    let mut eval:HashSet<String>=HashSet::new();
    let mut eval_rows:u64=0;
    for (group,count) in groups{
        if eval_rows>=target{break;}
        eval.insert(group.clone());
        eval_rows+=*count;
    }
    if eval.len()>=groups.len(){
        if let Some((last,_))=groups.last(){eval.remove(last);}
    }
    if eval.is_empty()||eval.len()>=groups.len(){return Err("group-wise split produced an empty split".into());}
    Ok(eval)
}
#[derive(Clone,Debug)]
pub(crate) struct GroupInfo{pub group:String,pub language:String,pub rows:u64}
#[derive(Clone,Debug)]
pub(crate) struct SplitPlan{pub train:HashSet<String>,pub eval:HashSet<String>,pub skipped:HashSet<String>}
/// Target-ratio group selection (master plan section 33): for each of
/// fa-AF/en/ar, whole groups are selected in a deterministic rotated order
/// (SHA-256 of `salt:group`) until the row target implied by the track's
/// LanguageMix is reached. Groups of untargeted languages (ppm 0, including
/// the "unknown" bucket) are skipped — excluded, but returned in `skipped`
/// so the export accounts for every eligible group. Selected groups are
/// then split per language (~5% of rows to eval, whole groups only, and a
/// language with >= 2 selected groups always keeps >= 1 in train). The
/// salt rotates per export (a persisted counter), so excluded groups
/// rotate across exports instead of being excluded forever. Group
/// integrity is absolute: each group lands in exactly one of
/// train/eval/skipped, and the plan is a pure function of its inputs.
pub(crate) fn plan_targeted_split(groups:&[GroupInfo],target:LanguageMix,salt:u64)->Result<SplitPlan,String>{
    if !target.validate(){return Err("invalid target language mix".into());}
    if groups.is_empty(){return Err("no source groups for targeted split".into());}
    let ppm_of=|language:&str|match language{"fa-AF"=>target.fa_af_ppm,"en"=>target.en_ppm,"ar"=>target.ar_ppm,_=>0};
    let mut total:u128=0;
    for g in groups{
        if g.rows==0{return Err("source group with zero rows".into());}
        total+=u128::from(g.rows);
    }
    if total<2{return Err("at least two samples required".into());}
    let rotation_key=|group:&str|sha256_hex(format!("{salt}:{group}").as_bytes());
    let (mut train,mut eval,mut skipped)=(HashSet::new(),HashSet::new(),HashSet::new());
    for language in ["fa-AF","en","ar"]{
        let ppm=ppm_of(language);
        let mut mine:Vec<&GroupInfo>=groups.iter().filter(|g|g.language==language).collect();
        if mine.is_empty(){continue;}
        mine.sort_by(|a,b|rotation_key(&a.group).cmp(&rotation_key(&b.group)).then_with(||a.group.cmp(&b.group)));
        let lang_rows:u128=mine.iter().map(|g|u128::from(g.rows)).sum();
        let desired=if ppm==0{0}else{((total*u128::from(ppm)+500_000)/1_000_000).max(1).min(lang_rows)};
        let mut taken_len=0usize;
        let mut taken_rows:u128=0;
        for g in &mine{
            if taken_rows>=desired{break;}
            taken_len+=1;taken_rows+=u128::from(g.rows);
        }
        for (i,g) in mine.iter().enumerate(){
            if i>=taken_len{skipped.insert(g.group.clone());}
        }
        let taken=&mine[..taken_len];
        if taken.len()<2{
            if let Some(only)=taken.first(){train.insert(only.group.clone());}
            continue;
        }
        let eval_target=(taken_rows/20).max(1);
        let mut eval_rows:u128=0;
        let mut train_left=taken.len();
        for g in taken{
            if eval_rows>=eval_target||train_left<=1{break;}
            eval.insert(g.group.clone());eval_rows+=u128::from(g.rows);train_left-=1;
        }
        for g in taken{
            if !eval.contains(&g.group){train.insert(g.group.clone());}
        }
    }
    for g in groups{
        if !matches!(g.language.as_str(),"fa-AF"|"en"|"ar"){skipped.insert(g.group.clone());}
    }
    if train.is_empty()||eval.is_empty(){return Err("targeted split produced an empty split".into());}
    Ok(SplitPlan{train,eval,skipped})
}
/// Streaming dataset writer: dedups by SHA-256 of the JSONL line, routes whole
/// groups to train/eval, hashes each split incrementally, and finally writes
/// a LLaMA-Factory `dataset_info.json` next to the data (Step 4 contract).
pub(crate) struct DatasetWriter{
    dir:PathBuf,train_path:PathBuf,eval_path:PathBuf,
    train_file:std::io::BufWriter<std::fs::File>,eval_file:std::io::BufWriter<std::fs::File>,
    eval_groups:HashSet<String>,skipped_groups:HashSet<String>,target_lang_mix:LanguageMix,export_salt:u64,skipped_rows:usize,
    seen:HashSet<String>,languages:BTreeMap<String,usize>,
    train_count:usize,eval_count:usize,scanned_count:usize,reasoning_count:usize,
    output_bytes:usize,train_hasher:Sha256,eval_hasher:Sha256,finished:bool,
}
impl DatasetWriter{
    pub(crate) fn new(dir:&Path,track_label:&str,eval_groups:HashSet<String>,skipped_groups:HashSet<String>,target_lang_mix:LanguageMix,export_salt:u64)->Result<Self,String>{
        let _=track_label;
        std::fs::create_dir(dir).map_err(|e|format!("create export dir {}: {e}",dir.display()))?;
        let train_path=dir.join("train.jsonl");
        let eval_path=dir.join("eval.jsonl");
        let train_file=std::fs::File::create(&train_path).map_err(|e|e.to_string())?;
        let eval_file=std::fs::File::create(&eval_path).map_err(|e|e.to_string())?;
        Ok(Self{dir:dir.to_path_buf(),train_path,eval_path,
            train_file:std::io::BufWriter::with_capacity(1024*1024,train_file),
            eval_file:std::io::BufWriter::with_capacity(1024*1024,eval_file),
            eval_groups,skipped_groups,target_lang_mix,export_salt,skipped_rows:0,
            seen:HashSet::new(),languages:BTreeMap::new(),
            train_count:0,eval_count:0,scanned_count:0,reasoning_count:0,output_bytes:0,
            train_hasher:Sha256::new(),eval_hasher:Sha256::new(),finished:false})
    }
    pub(crate) fn scanned_count(&self)->usize{self.scanned_count}
    pub(crate) fn write(&mut self,input:&DatasetInput)->Result<(),String>{
        self.scanned_count+=1;
        if self.scanned_count>DATASET_MAX_ROWS{return Err("dataset row limit exceeded".into());}
        // Target-ratio exclusion (master plan section 33): counted, never
        // written, and never deduplicated into `seen` — the row simply was
        // not selected for this export's rotation.
        if self.skipped_groups.contains(&input.group){self.skipped_rows+=1;return Ok(());}
        let digest=sha256_hex(input.line.as_bytes());
        if !self.seen.insert(digest){return Ok(());}
        let row_bytes=input.line.len()+1;
        self.output_bytes=self.output_bytes.checked_add(row_bytes).ok_or("dataset size overflow")?;
        if self.output_bytes>DATASET_MAX_BYTES{return Err("dataset byte limit exceeded".into());}
        *self.languages.entry(input.language.clone()).or_insert(0)+=1;
        if input.has_reasoning{self.reasoning_count+=1;}
        if self.eval_groups.contains(&input.group){
            self.eval_file.write_all(input.line.as_bytes()).and_then(|_|self.eval_file.write_all(b"\n")).map_err(|e|e.to_string())?;
            self.eval_hasher.update(input.line.as_bytes());self.eval_hasher.update(b"\n");
            self.eval_count+=1;
        }else{
            self.train_file.write_all(input.line.as_bytes()).and_then(|_|self.train_file.write_all(b"\n")).map_err(|e|e.to_string())?;
            self.train_hasher.update(input.line.as_bytes());self.train_hasher.update(b"\n");
            self.train_count+=1;
        }
        Ok(())
    }
    pub(crate) fn flush(&mut self)->Result<(),String>{
        self.train_file.flush().map_err(|e|e.to_string())?;
        self.eval_file.flush().map_err(|e|e.to_string())?;
        Ok(())
    }
    pub(crate) fn finish(mut self,track_label:&str)->Result<DatasetStats,String>{
        self.flush()?;
        if self.train_count==0||self.eval_count==0{return Err("dataset export produced an empty split".into());}
        let train_sha=self.train_hasher.clone().finalize().iter().map(|b|format!("{b:02x}")).collect::<String>();
        let eval_sha=self.eval_hasher.clone().finalize().iter().map(|b|format!("{b:02x}")).collect::<String>();
        let digest=sha256_hex(format!("madar-dataset-v2\ntrain_sha={train_sha}\neval_sha={eval_sha}\ntrain_count={}\neval_count={}\n",self.train_count,self.eval_count).as_bytes());
        let info=if track_label=="nightly_experience"{
            "{\"madar_nightly_train\":{\"file_name\":\"train.jsonl\",\"formatting\":\"sharegpt\",\"columns\":{\"messages\":\"conversations\"},\"tags\":{\"role_tag\":\"role\",\"content_tag\":\"content\",\"user_tag\":\"user\",\"assistant_tag\":\"assistant\"}},\"madar_nightly_eval\":{\"file_name\":\"eval.jsonl\",\"formatting\":\"sharegpt\",\"columns\":{\"messages\":\"conversations\"},\"tags\":{\"role_tag\":\"role\",\"content_tag\":\"content\",\"user_tag\":\"user\",\"assistant_tag\":\"assistant\"}}}"
        }else{
            "{\"madar_weekly_train\":{\"file_name\":\"train.jsonl\",\"columns\":{\"prompt\":\"text\"}},\"madar_weekly_eval\":{\"file_name\":\"eval.jsonl\",\"columns\":{\"prompt\":\"text\"}}}"
        };
        std::fs::write(self.dir.join("dataset_info.json"),info).map_err(|e|e.to_string())?;
        // Export provenance sidecar (separate from LLaMA-Factory's
        // dataset_info.json, whose top level must stay dataset names):
        // target mix, rotation salt, actual mix and exclusion accounting.
        let langs_json=self.languages.iter().map(|(k,v)|format!("{}:{}",crate::json::json_string(k),v)).collect::<Vec<_>>().join(",");
        let stats_json=format!("{{\"track\":{},\"export_salt\":{},\"target_lang_mix\":{},\"sha256\":{},\"train_count\":{},\"eval_count\":{},\"scanned_count\":{},\"reasoning_count\":{},\"skipped_groups\":{},\"skipped_rows\":{},\"languages\":{{{}}}}}",
            crate::json::json_string(track_label),self.export_salt,self.target_lang_mix.json(),crate::json::json_string(&digest),
            self.train_count,self.eval_count,self.scanned_count,self.reasoning_count,self.skipped_groups.len(),self.skipped_rows,langs_json);
        std::fs::write(self.dir.join("export_stats.json"),stats_json).map_err(|e|e.to_string())?;
        let stats=DatasetStats{sample_count:self.train_count+self.eval_count,train_count:self.train_count,eval_count:self.eval_count,
            scanned_count:self.scanned_count,reasoning_count:self.reasoning_count,languages:self.languages.clone(),
            train_path:self.train_path.clone(),eval_path:self.eval_path.clone(),sha256:digest,
            target_lang_mix:self.target_lang_mix,skipped_groups:self.skipped_groups.len(),skipped_rows:self.skipped_rows,export_salt:self.export_salt};
        self.finished=true;
        Ok(stats)
    }
}
impl Drop for DatasetWriter{
    fn drop(&mut self){
        if !self.finished{let _=std::fs::remove_dir_all(&self.dir);}
    }
}
pub(crate) fn write_dataset(dir:&Path,track_label:&str,mut rows:Vec<DatasetInput>)->Result<DatasetStats,String>{
    rows.sort_by(|a,b|a.group.cmp(&b.group).then_with(||a.line.cmp(&b.line)));
    let mut counts:BTreeMap<String,u64>=BTreeMap::new();
    for row in &rows{*counts.entry(row.group.clone()).or_insert(0)+=1;}
    let groups:Vec<(String,u64)>=counts.into_iter().collect();
    let eval_groups=plan_group_split(&groups)?;
    let mut writer=DatasetWriter::new(dir,track_label,eval_groups,HashSet::new(),LanguageMix::default(),0)?;
    for row in &rows{writer.write(row)?;}
    writer.finish(track_label)
}
#[test]
fn opt33_targeted_split(){
    let gi=|group:&str,language:&str,rows:u64|GroupInfo{group:group.into(),language:language.into(),rows};
    // 30 fa-AF + 3 en + 3 ar groups x10 rows (total 360). Equal-thirds
    // targets: fa-AF desired = 120 rows (12 groups), en/ar take all (30).
    let mut groups=Vec::new();
    for i in 0..30{groups.push(gi(&format!("fa-{i:02}"),"fa-AF",10));}
    for i in 0..3{groups.push(gi(&format!("en-{i}"),"en",10));groups.push(gi(&format!("ar-{i}"),"ar",10));}
    let plan=plan_targeted_split(&groups,LanguageMix::default(),7).unwrap();
    let selected=|plan:&SplitPlan,prefix:&str|plan.train.iter().chain(plan.eval.iter()).filter(|g|g.starts_with(prefix)).count();
    assert_eq!(selected(&plan,"fa-"),12);
    assert_eq!(plan.skipped.iter().filter(|g|g.starts_with("fa-")).count(),18);
    assert!(plan.skipped.iter().all(|g|g.starts_with("fa-")));
    assert!(plan.train.is_disjoint(&plan.eval)&&plan.train.is_disjoint(&plan.skipped)&&plan.eval.is_disjoint(&plan.skipped));
    assert_eq!(plan.train.len()+plan.eval.len()+plan.skipped.len(),groups.len());
    for prefix in ["fa-","en-","ar-"]{assert!(plan.eval.iter().any(|g|g.starts_with(prefix)),"{prefix} missing from eval");}
    let again=plan_targeted_split(&groups,LanguageMix::default(),7).unwrap();
    assert_eq!((&plan.train,&plan.eval,&plan.skipped),(&again.train,&again.eval,&again.skipped),"plan must be deterministic");
    let rotated=plan_targeted_split(&groups,LanguageMix::default(),8).unwrap();
    assert_ne!(rotated.train,plan.train,"salt must rotate the selection");
    // Zero-ppm language is fully skipped; unknown bucket is always skipped.
    let no_ar=LanguageMix{fa_af_ppm:500000,en_ppm:500000,ar_ppm:0};
    let plan=plan_targeted_split(&groups,no_ar,7).unwrap();
    assert_eq!(plan.skipped.iter().filter(|g|g.starts_with("ar-")).count(),3);
    assert!(!plan.train.iter().chain(plan.eval.iter()).any(|g|g.starts_with("ar-")));
    let mut with_unknown=groups.clone();with_unknown.push(gi("zz-1","unknown",10));
    let plan=plan_targeted_split(&with_unknown,LanguageMix::default(),7).unwrap();
    assert!(plan.skipped.contains("zz-1"));
    // Fail-closed edges: bad target, zero-row group, empty eval split.
    assert!(plan_targeted_split(&groups,LanguageMix{fa_af_ppm:1,en_ppm:1,ar_ppm:1},7).is_err());
    assert!(plan_targeted_split(&[gi("a","en",0),gi("b","en",5)],LanguageMix::default(),7).is_err());
    assert!(plan_targeted_split(&[gi("a","fa-AF",10),gi("b","en",10),gi("c","ar",10)],LanguageMix::default(),7).is_err());
}
#[test]
fn opt16_2_dedup_split_jsonl(){
    fn temp_dir()->PathBuf{std::env::temp_dir().join(format!("madar-evo-test-{}-{}",std::process::id(),crate::mysql::simple_uuid()))}
    let make_rows=|groups:std::ops::Range<i32>|->Vec<DatasetInput>{
        groups.map(|i|DatasetInput{
            line:experience_line(&format!("question {i}"),"answer\n\"quoted\"").unwrap(),
            language:"en".into(),group:format!("group-{i:02}"),has_reasoning:false,
        }).collect()
    };
    let rows=make_rows(0..20);
    let mut with_dup=rows.clone();with_dup.push(rows[0].clone());
    let dir_a=temp_dir();
    let a=write_dataset(&dir_a,"nightly_experience",with_dup).unwrap();
    assert_eq!((a.sample_count,a.train_count,a.eval_count,a.scanned_count),(20,19,1,21));
    assert_eq!(a.languages["en"],20);
    let mut reversed=make_rows(0..20);reversed.reverse();reversed.push(rows[0].clone());
    let dir_b=temp_dir();
    let b=write_dataset(&dir_b,"nightly_experience",reversed).unwrap();
    assert_eq!(a.sha256,b.sha256,"export digest must not depend on input order");
    for name in ["train.jsonl","eval.jsonl","dataset_info.json"]{
        assert_eq!(std::fs::read(dir_a.join(name)).unwrap(),std::fs::read(dir_b.join(name)).unwrap(),"{name}");
    }
    for line in std::fs::read_to_string(&a.train_path).unwrap().lines().chain(std::fs::read_to_string(&a.eval_path).unwrap().lines()){
        assert!(crate::json::Json::parse(line).is_some());
    }
    assert!(book_line("short").is_none());
    assert!(book_line(&"س".repeat(50)).is_some());
    assert!(book_line(&format!("{}\u{fffd}", "x ".repeat(30))).is_none());
    assert!(experience_line("","answer").is_none());
    let with_reasoning=experience_line_with_reasoning("q?","because evidence","a").unwrap();
    assert!(with_reasoning.contains("Reasoning:"));
    assert!(with_reasoning.contains("Answer:"));
    assert_eq!(LanguageMix::default().fa_af_ppm,333334);
    assert!(write_dataset(&temp_dir(),"weekly_books",make_rows(0..2).into_iter().map(|mut r|{r.group="only".into();r}).collect()).is_err());
    std::fs::remove_dir_all(&dir_a).unwrap();
    std::fs::remove_dir_all(&dir_b).unwrap();
}
