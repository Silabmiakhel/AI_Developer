//! Governed Qwen adaptation infrastructure. No training execution or chat routing.
pub(crate) const DEFAULT_BASE_MODEL:&str="Qwen/Qwen3.5-9B";
pub(crate) const SMALL_BASE_MODEL:&str="Qwen/Qwen3.5-4B";
#[derive(Clone,Debug)]
pub(crate) struct IdleEvolutionConfig{
    pub enabled:bool,pub min_idle_secs:u64,pub max_gpu_mem_used_mb:u64,
    pub safetensors_dir:String,pub gguf_dir:String,
    pub nightly_lora_rank:u32,pub nightly_lora_alpha:u32,
    pub nightly_min_samples:u64,pub weekly_min_samples:u64,
    pub weekly_interval_secs:u64,pub base_model:String,
}
impl Default for IdleEvolutionConfig{
    fn default()->Self{Self{enabled:false,min_idle_secs:900,max_gpu_mem_used_mb:1000,
        safetensors_dir:"model_evolution/safetensors".into(),gguf_dir:"model_evolution/gguf".into(),
        nightly_lora_rank:16,nightly_lora_alpha:32,nightly_min_samples:32,weekly_min_samples:128,
        weekly_interval_secs:604800,base_model:DEFAULT_BASE_MODEL.into()}}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Track{WeeklyBooks,NightlyExperience}
impl Track{pub(crate) fn label(self)->&'static str{match self{Self::WeeklyBooks=>"weekly_books",Self::NightlyExperience=>"nightly_experience"}}}
pub(crate) fn can_start_gpu_training(c:&IdleEvolutionConfig,track:Track,active_chats:u64,idle_secs:u64,new_samples:u64,gpu_mem_used_mb:Option<u64>)->bool{
    let minimum=match track{Track::WeeklyBooks=>c.weekly_min_samples,Track::NightlyExperience=>c.nightly_min_samples};
    c.enabled&&active_chats==0&&c.min_idle_secs>0&&idle_secs>=c.min_idle_secs&&minimum>0&&new_samples>=minimum&&gpu_mem_used_mb.is_some_and(|used|used<c.max_gpu_mem_used_mb)
}
pub(crate) fn build_madar_version_tag(seq:u32,yyyymmdd:&str)->Result<String,&'static str>{
    if !(1..=999).contains(&seq)||yyyymmdd.len()!=8||!yyyymmdd.bytes().all(|b|b.is_ascii_digit()){return Err("invalid version sequence or date");}
    let y=yyyymmdd[..4].parse::<u32>().unwrap();let m=yyyymmdd[4..6].parse::<u32>().unwrap();let d=yyyymmdd[6..].parse::<u32>().unwrap();
    let leap=y%4==0&&(y%100!=0||y%400==0);
    let days=match m{1|3|5|7|8|10|12=>31,4|6|9|11=>30,2 if leap=>29,2=>28,_=>0};
    if y==0||d==0||d>days{return Err("invalid calendar date");}
    Ok(format!("madar-v{:03}-{}",seq,yyyymmdd))
}
pub(crate) fn valid_version_tag(tag:&str)->bool{
    if tag.len()!=19||!tag.is_ascii()||!tag.starts_with("madar-v")||&tag[10..11]!="-" {return false;}
    tag[7..10].parse::<u32>().ok().and_then(|n|build_madar_version_tag(n,&tag[11..]).ok()).as_deref()==Some(tag)
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) struct LanguageMix{pub fa_af_ppm:u32,pub en_ppm:u32,pub ar_ppm:u32}
impl Default for LanguageMix{fn default()->Self{Self{fa_af_ppm:500000,en_ppm:350000,ar_ppm:150000}}}
impl LanguageMix{
    pub(crate) fn validate(self)->bool{u64::from(self.fa_af_ppm)+u64::from(self.en_ppm)+u64::from(self.ar_ppm)==1_000_000}
    pub(crate) fn json(self)->String{format!("{{\"fa-AF\":{},\"en\":{},\"ar\":{}}}",self.fa_af_ppm,self.en_ppm,self.ar_ppm)}
}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) struct QualityScores{pub eval:u32,pub reasoning:u32}
impl QualityScores{pub(crate) fn valid(self)->bool{self.eval<=1_000_000&&self.reasoning<=1_000_000}}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
pub(crate) enum Promotion{Active,RolledBack}
pub(crate) fn promote_or_rollback(candidate:QualityScores,active:Option<QualityScores>)->Result<Promotion,&'static str>{
    if !candidate.valid()||active.is_some_and(|s|!s.valid()){return Err("invalid quality scores");}
    Ok(if active.is_some_and(|s|candidate.eval<s.eval||candidate.reasoning<s.reasoning){Promotion::RolledBack}else{Promotion::Active})
}
pub(crate) struct ModelVersion{
    pub version_tag:String,pub track:Track,pub base_model:String,pub parent_version_tag:Option<String>,
    pub weights_path:String,pub gguf_path:String,pub dataset_digest:String,pub sample_count:u64,pub lang_mix:LanguageMix,
}
impl ModelVersion{
    pub(crate) fn validate(&self)->bool{
        let field=|s:&str,max:usize|!s.is_empty()&&s.trim()==s&&s.chars().count()<=max&&!s.chars().any(char::is_control);
        valid_version_tag(&self.version_tag)&&self.parent_version_tag.as_ref().is_none_or(|p|valid_version_tag(p)&&p!=&self.version_tag)
        &&field(&self.base_model,191)&&self.base_model.starts_with("Qwen/")
        &&field(&self.weights_path,1000)&&field(&self.gguf_path,1000)
        &&self.dataset_digest.len()==64&&self.dataset_digest.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b))
        &&self.sample_count>0&&self.lang_mix.validate()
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
    #[test]fn opt16_1_tag_and_language_mix(){
        assert_eq!(build_madar_version_tag(1,"20261225").unwrap(),"madar-v001-20261225");
        assert!(valid_version_tag("madar-v999-20240229"));
        for date in ["20230229","20261301","20260431","00000101","2026122x"]{assert!(build_madar_version_tag(1,date).is_err());}
        assert!(build_madar_version_tag(0,"20261225").is_err());assert!(build_madar_version_tag(1000,"20261225").is_err());
        assert!(LanguageMix::default().validate());assert!(!LanguageMix{fa_af_ppm:u32::MAX,en_ppm:0,ar_ppm:0}.validate());
    }
}
