
 //! Internal governed skill descriptors, not executable rules.
use super::{identity::EvidenceIdentity,experience_distillation::{DistilledExperience,ExperienceVerdict},typed_synthesis::{MAX_SOURCES,MAX_REASONING_DEPTH}};
use std::collections::{HashMap,HashSet,BTreeMap};

#[derive(Debug,PartialEq,Eq)]
pub(crate) struct TeacherCalibration {
    pub teacher_model:String,
    pub teacher_version:String,
    pub distilled_count:usize,
    pub contested_count:usize,
    pub unsupported_count:usize,
    pub reliability_ppm:u32,
}
#[derive(Debug,PartialEq,Eq)]
pub(crate) struct DistilledSkill {
    pub skill_id:EvidenceIdentity,
    pub target_claim:EvidenceIdentity,
    pub required_premises:Vec<EvidenceIdentity>,
    pub supporting_experiences:Vec<EvidenceIdentity>,
    pub skill_confidence_ppm:u32,
    pub min_supporting_books:usize,
    pub depth:usize,
}
fn reliability(s:usize,c:usize,u:usize)->u32 {
    (1_000_000u64*(s as u64+1)/(s as u64+3*c as u64+u as u64+4)) as u32
}
fn canonical(ids:&mut [EvidenceIdentity]) {
    ids.sort_unstable_by(|a,b|a.as_bytes().cmp(b.as_bytes()));
}
pub(crate) fn synthesize_governed_skills(experiences:&[DistilledExperience],
    trace_premises:&[(EvidenceIdentity,Vec<EvidenceIdentity>)])
    ->Result<(Vec<TeacherCalibration>,Vec<DistilledSkill>),&'static str> {
    if experiences.len()>MAX_SOURCES || trace_premises.len()>MAX_SOURCES { return Err("skill input budget"); }
    let mut mapping=HashMap::new();
    for (id,p) in trace_premises {
        if p.is_empty() || p.len()>MAX_SOURCES || mapping.insert(*id,p).is_some() { return Err("invalid skill premise mapping"); }
    }
    let mut seen=HashSet::new();
    let mut counts:BTreeMap<(&str,&str),(usize,usize,usize)>=BTreeMap::new();
    let mut groups:HashMap<EvidenceIdentity,Vec<(&DistilledExperience,Vec<EvidenceIdentity>)>>=HashMap::new();
    let mut blocked=HashSet::new();
    for e in experiences {
        if !seen.insert(e.experience_id) || e.teacher_model.trim().is_empty() || e.teacher_model.len()>512 ||
            e.teacher_version.trim().is_empty() || e.teacher_version.len()>256 || e.confidence_ppm>1_000_000 ||
            e.depth>MAX_REASONING_DEPTH || e.min_supporting_books>MAX_SOURCES || e.root_evidence>MAX_SOURCES ||
            e.contested_ancestors>MAX_SOURCES { return Err("invalid experience"); }
        let c=counts.entry((&e.teacher_model,&e.teacher_version)).or_default();
        match e.verdict {
            ExperienceVerdict::Distilled=>{
                if e.contested_ancestors!=0 || e.min_supporting_books==0 || e.root_evidence==0 || e.confidence_ppm==0 { return Err("invalid distilled experience"); }
                c.0+=1;
                let mut p=(*mapping.get(&e.experience_id).ok_or("missing skill premises")?).clone();
                canonical(&mut p);
                if p.contains(&e.target_claim) || p.windows(2).any(|w|w[0]==w[1]) { return Err("invalid skill premises"); }
                let mut encoded=String::with_capacity(p.len()*128);
                for id in &p { encoded.push_str(&id.to_hex()); }
                if EvidenceIdentity::derive("typed-derivation-v1",&e.target_claim.to_hex(),&encoded)!=e.derivation_digest { return Err("skill provenance mismatch"); }
                groups.entry(e.target_claim).or_default().push((e,p));
            }
            ExperienceVerdict::QuarantinedContested=>{c.1+=1; blocked.insert(e.target_claim);}
            ExperienceVerdict::RejectedUnsupported=>{c.2+=1; blocked.insert(e.target_claim);}
        }
    }
    if mapping.keys().any(|id|!seen.contains(id)) { return Err("unknown experience mapping"); }
    let mut calibrations:Vec<_>=counts.iter().map(|(&(m,v),&(s,c,u))|TeacherCalibration{
        teacher_model:m.into(),teacher_version:v.into(),distilled_count:s,contested_count:c,unsupported_count:u,
        reliability_ppm:reliability(s,c,u)}).collect();
    calibrations.sort_unstable_by(|a,b|b.reliability_ppm.cmp(&a.reliability_ppm).then_with(||a.teacher_model.cmp(&b.teacher_model)).then_with(||a.teacher_version.cmp(&b.teacher_version)));
    let mut skills=Vec::new();
    for (target,items) in groups {
        if blocked.contains(&target) { continue; }
        let mut premises=HashSet::new();
        let mut supporting=Vec::new();
        let mut confidence=1_000_000u32;
        let mut books=usize::MAX;
        let mut depth=0;
        for (e,p) in items {
            premises.extend(p);
            if premises.len()>MAX_SOURCES { return Err("skill premise budget"); }
            supporting.push(e.experience_id);
            let &(s,c,u)=counts.get(&(e.teacher_model.as_str(),e.teacher_version.as_str())).ok_or("missing calibration")?;
            confidence=confidence.min((e.confidence_ppm as u64*reliability(s,c,u) as u64/1_000_000) as u32);
            books=books.min(e.min_supporting_books);
            depth=depth.max(e.depth);
        }
        let mut required:Vec<_>=premises.into_iter().collect();
        canonical(&mut required); canonical(&mut supporting);
        let mut encoded=format!("{}:",required.len());
        for id in &required { encoded.push_str(&id.to_hex()); }
        encoded.push_str(&format!("{}:",supporting.len()));
        for id in &supporting { encoded.push_str(&id.to_hex()); }
        skills.push(DistilledSkill{skill_id:EvidenceIdentity::derive("distilled-skill-v1",&target.to_hex(),&encoded),
            target_claim:target,required_premises:required,supporting_experiences:supporting,
            skill_confidence_ppm:confidence,min_supporting_books:books,depth});
    }
    skills.sort_unstable_by(|a,b|b.skill_confidence_ppm.cmp(&a.skill_confidence_ppm).then_with(||a.skill_id.as_bytes().cmp(b.skill_id.as_bytes())));
    Ok((calibrations,skills))
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) fn fixture(n:usize,verdict:ExperienceVerdict)->(DistilledExperience,(EvidenceIdentity,Vec<EvidenceIdentity>)) {
        let id=EvidenceIdentity::derive("test","experience",&n.to_string());
        let target=EvidenceIdentity::derive("test","target",if n==3 {"other"} else {"shared"});
        let premise=EvidenceIdentity::derive("test","premise",&n.to_string());
        let digest=EvidenceIdentity::derive("typed-derivation-v1",&target.to_hex(),&premise.to_hex());
        (DistilledExperience{experience_id:id,target_claim:target,derivation_digest:digest,verdict,
            confidence_ppm:if verdict==ExperienceVerdict::Distilled {500000}else{0},depth:1,min_supporting_books:1,
            root_evidence:2,contested_ancestors:0,teacher_model:"teacher".into(),teacher_version:"1".into(),trace_id:n.to_string()},(id,vec![premise]))
    }
    #[test]
    fn conservative_calibration() {
        assert_eq!(reliability(1,0,0),400000);
        assert_eq!(reliability(1,1,0),250000);
        assert!(reliability(1,1,0)<reliability(1,0,1));
    }
    #[test]
    fn only_distilled_skills() {
        let (a,p)=fixture(1,ExperienceVerdict::Distilled);
        let (b,q)=fixture(3,ExperienceVerdict::QuarantinedContested);
        let (c,s)=synthesize_governed_skills(&[a,b],&[p,q]).unwrap();
        assert_eq!(c[0].contested_count,1);
        assert_eq!(s.len(),1); assert_eq!(s[0].supporting_experiences.len(),1);
        assert_eq!(s[0].skill_confidence_ppm,125000);
    }
    #[test]
    fn skill_canonical_merge() {
        let (a,p)=fixture(1,ExperienceVerdict::Distilled);
        let (b,q)=fixture(2,ExperienceVerdict::Distilled);
        let x=synthesize_governed_skills(&[a,b],&[p,q]).unwrap();
        let (a,p)=fixture(1,ExperienceVerdict::Distilled);
        let (b,q)=fixture(2,ExperienceVerdict::Distilled);
        let y=synthesize_governed_skills(&[b,a],&[q,p]).unwrap();
        assert_eq!(x,y); assert_eq!(x.1.len(),1); assert_eq!(x.1[0].required_premises.len(),2);
        assert_eq!(x.1[0].supporting_experiences.len(),2);
    }
    #[test]
    fn skill_rejects_tampered_provenance_and_blocks_conflict() {
        let (a,mut p)=fixture(1,ExperienceVerdict::Distilled);
        p.1[0]=a.target_claim;
        assert!(synthesize_governed_skills(&[a],&[p]).is_err());
        let (a,p)=fixture(1,ExperienceVerdict::Distilled);
        let (b,q)=fixture(2,ExperienceVerdict::QuarantinedContested);
        assert!(synthesize_governed_skills(&[a,b],&[p,q]).unwrap().1.is_empty());
    }
}
