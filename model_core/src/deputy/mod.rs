//! Initial Deputy policy configuration. No training engine is enabled.
pub(crate) mod typed_synthesis;
pub(crate) use typed_synthesis::run_typed_synthesis_cycle;
/// Deputy policy flags, persisted as `deputy.*` KV settings and editable
/// by staff through the web panel (token-gated POST /deputy/settings).
/// Defaults are the safe configuration: the deputy is disabled and every
/// authorization/evidence/validation/approval requirement is on. A stored
/// value that does not parse falls back to the safe default for that flag —
/// never to the permissive direction. These flags are governance policy
/// records; flipping them does not by itself enable any training engine.
pub fn settings_json(db: Option<&crate::mysql::Mysql>) -> String {
    let flag = |key: &str, default: bool| -> bool {
        let stored = db.and_then(|db| db.get_setting(&format!("deputy.{key}")).ok().flatten());
        match stored.as_deref().map(str::trim) {
            Some("1") | Some("true") | Some("TRUE") | Some("True") => true,
            Some("0") | Some("false") | Some("FALSE") | Some("False") => false,
            _ => default,
        }
    };
    let enabled = flag("enabled", false);
    format!(r#"{{"ok":true,"settings":{{"enabled":{},"automatic_learning":{},"weight_training":{},"teacher_authorization_required":{},"kb_evidence_required":{},"validation_required":{},"approval_required":{},"persistent_memory_ready":false,"status":"{}"}},"evidence_cycles":{}}}"#,
        enabled,
        flag("automatic_learning", false),
        flag("weight_training", false),
        flag("teacher_authorization_required", true),
        flag("kb_evidence_required", true),
        flag("validation_required", true),
        flag("approval_required", true),
        if enabled { "enabled" } else { "not_configured" },
        status_json())
}

#[cfg(test)]
mod tests {
    #[test]
    fn training_is_disabled_by_default() {
        let json = crate::json::Json::parse(&super::settings_json(None)).unwrap();
        let settings = json.get("settings").unwrap();
        assert_eq!(settings.get_bool("automatic_learning"), Some(false));
        assert_eq!(settings.get_bool("weight_training"), Some(false));
        assert_eq!(settings.get_bool("validation_required"), Some(true));
    }
}

// Explicit internal experiment hooks only. No request handler calls these.
// Authorization and KB provenance must be verified by the trusted caller.
use crate::kernel::evidence::live_snapshot::{publish_batch, run_experiment, validate_experiment_bounds, ExperimentReport};

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

static COMPLETED: AtomicU64 = AtomicU64::new(0);
static FAILED: AtomicU64 = AtomicU64::new(0);
static REJECTED: AtomicU64 = AtomicU64::new(0);
static ATTEMPTS: AtomicU64 = AtomicU64::new(0);
static FALLBACKS: AtomicU64 = AtomicU64::new(0);
static DENIALS: AtomicU64 = AtomicU64::new(0);
static EXPERIMENT_US: AtomicU64 = AtomicU64::new(0);

fn add(counter: &AtomicU64, n: u64) {
    let _ = counter.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| Some(v.saturating_add(n)));
}

/// Attestations supplied by the trusted internal caller, not user request flags.
/// This hook does not independently authenticate or verify KB provenance.
pub(crate) struct CycleApproval {
    pub teacher_authorized: bool,
    pub kb_evidence_verified: bool,
    pub validation_approved: bool,
    pub experiment_approved: bool,
}

#[derive(Debug)]
pub(crate) struct CycleReport {
    pub experiment: ExperimentReport,
    pub publication_us: u64,
    pub experiment_us: u64,
}

fn micros(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX)
}

/// Explicit experiment only. Never called by ordinary user routing.
/// Relations are supplied by the verified KB caller, not inferred from text here.
/// Publication can succeed even if a subsequent experiment fails or is superseded.
pub(crate) fn run_governed_evidence_cycle(
    approval: &CycleApproval, expected_generation: u64, names: &[&str],
    relations: &[(&str, &str)], roots: &[usize], limit: usize,
) -> Result<CycleReport, &'static str> {
    if !approval.is_approved() {
        add(&REJECTED, 1);
        return Err("evidence cycle not approved");
    }
    let result = (|| {
        validate_experiment_bounds(names.len(), roots, limit)?;
        let start = Instant::now();
        let generation = publish_batch(true, expected_generation, names, relations)?;
        let publication_us = micros(start);
        let start = Instant::now();
        let experiment = run_experiment(true, generation, roots, limit)?;
        let experiment_us = micros(start);
        Ok(CycleReport { experiment, publication_us, experiment_us })
    })();
    match &result {
        Ok(report) => {
            add(&ATTEMPTS, report.experiment.attempts);
            add(&FALLBACKS, report.experiment.sparse_fallbacks);
            add(&DENIALS, report.experiment.budget_denials);
            add(&EXPERIMENT_US, report.experiment_us);
            add(&COMPLETED, 1);
        }
        Err(_) => add(&FAILED, 1),
    }
    result
}

/// Observational counters, not a transactional snapshot.
pub fn status_json() -> String {
    format!(r#"{{"automatic_learning":false,"completed":{},"failed":{},"rejected":{},"attempts":{},"sparse_fallbacks":{},"budget_denials":{},"experiment_total_us":{}}}"#,
        COMPLETED.load(Ordering::Relaxed), FAILED.load(Ordering::Relaxed),
        REJECTED.load(Ordering::Relaxed), ATTEMPTS.load(Ordering::Relaxed),
        FALLBACKS.load(Ordering::Relaxed), DENIALS.load(Ordering::Relaxed),
        EXPERIMENT_US.load(Ordering::Relaxed))
}

impl CycleApproval {
    pub(crate) fn is_approved(&self) -> bool {
        self.teacher_authorized && self.kb_evidence_verified &&
            self.validation_approved && self.experiment_approved
    }
}
impl CycleReport {
    pub(crate) fn to_json(&self) -> String {
        let e = &self.experiment;
        let p = &e.candidate;
        format!(r#"{{"ok":true,"snapshot_generation":{},"base_policy_version":{},"attempts":{},"sparse_fallbacks":{},"budget_denials":{},"publication_us":{},"experiment_us":{},"candidate":{{"max_dense_bytes":{},"max_dense_nodes":{},"min_discovered":{},"min_scanned":{}}},"policy_applied":false}}"#,
            e.snapshot_generation, e.base_policy_version, e.attempts, e.sparse_fallbacks,
            e.budget_denials, self.publication_us, self.experiment_us,
            p.max_dense_bytes, p.max_dense_nodes, p.min_discovered, p.min_scanned)
    }
}

pub(crate) type KbRow = (String,String,String,String,String);

/// Deterministic, typed, content-dependent identities. No raw text enters CSR.
/// A missing parent, duplicate identity or oversized batch fails closed.
pub(crate) fn kb_graph(book: &str, rows: &[KbRow])
    -> Result<(Vec<String>, Vec<(usize,usize)>), &'static str> {
    use crate::kernel::evidence::{identity, live_snapshot::{MAX_NODES, MAX_EDGES}};
    use std::collections::{HashMap, HashSet};
    if rows.is_empty() || rows.len()>MAX_NODES { return Err("KB graph bounds"); }
    let mut names = Vec::new();
    let mut edges = Vec::new();
    let mut ids = HashMap::new();
    let mut hashes = HashSet::new();
    for (kind,id,pk,pid,payload) in rows {
        if id.is_empty() || id.len()>36 || payload.len()>64 { return Err("invalid KB identity"); }
        let parent = match kind.as_str() {
            "book" if names.is_empty() && id==book && pk.is_empty() && pid.is_empty() => None,
            "chapter" if pk=="book" => Some((pk.as_str(),pid.as_str())),
            "section" if pk=="chapter" => Some((pk.as_str(),pid.as_str())),
            "chunk" if matches!(pk.as_str(),"book"|"chapter"|"section") && payload.len()==64 => Some((pk.as_str(),pid.as_str())),
            _ => return Err("invalid KB hierarchy"),
        };
        let index = names.len();
        let parent_index = match parent {
            Some(key) => Some(*ids.get(&key).ok_or("missing KB parent")?),
            None => None,
        };
        let name = identity(book, &format!("kb-v1:{}:{}",kind,id),
            &format!("{}:{}:{}",pk,pid,payload));
        if !hashes.insert(name.clone()) || ids.insert((kind.as_str(),id.as_str()),index).is_some() {
            return Err("duplicate KB identity");
        }
        names.push(name);
        if let Some(p) = parent_index {
            if edges.len()>=MAX_EDGES { return Err("KB edge bounds"); }
            edges.push((p,index));
        }
    }
    Ok((names,edges))
}

pub(crate) fn run_kb_cycle(db: &crate::mysql::Mysql, approval: &CycleApproval,
    generation: u64, book: &str, approval_id: &str, limit: usize)
    -> Result<CycleReport, &'static str> {
    if !approval.is_approved() { return Err("cycle not approved"); }
    if book.is_empty() || book.len()>36 || approval_id.is_empty() || approval_id.len()>36 {
        return Err("invalid KB selection");
    }
    let rows = db.deputy_kb_rows(book,approval_id).map_err(|_| "KB read failed")?;
    run_kb_rows(approval,generation,book,&rows,limit)
}

pub(crate) fn run_kb_rows(approval: &CycleApproval, generation: u64, book: &str,
    rows: &[KbRow], limit: usize) -> Result<CycleReport, &'static str> {
    let (names,edges) = kb_graph(book,rows)?;
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let relations: Vec<(&str,&str)> = edges.iter().map(|&(a,b)| (refs[a],refs[b])).collect();
    run_governed_evidence_cycle(approval,generation,&refs,&relations,&[0],limit)
}

pub(crate) fn validate_kb_selections(selections: &[(&str,&str)]) -> Result<(), &'static str> {
    let mut seen = std::collections::HashSet::new();
    if selections.is_empty() || selections.len()>1024 { return Err("KB book count bounds"); }
    for &(book,approval) in selections {
        if book.is_empty() || book.len()>36 || approval.is_empty() || approval.len()>36 ||
            !seen.insert(book.to_ascii_lowercase()) {
            return Err("invalid or duplicate KB selection");
        }
    }
    Ok(())
}

/// A disjoint forest: each book is validated independently before offsets
/// are applied. No cross-book edges or implicit semantic relationships.
fn kb_multi_graph(batches: &[(String,Vec<KbRow>)])
    -> Result<(Vec<String>,Vec<(usize,usize)>,Vec<usize>), &'static str> {
    use crate::kernel::evidence::live_snapshot::{MAX_NODES,MAX_EDGES};
    let mut names = Vec::new();
    let mut edges = Vec::new();
    let mut roots = Vec::new();
    let mut books = std::collections::HashSet::new();
    let mut identities = std::collections::HashSet::new();
    if batches.is_empty() || batches.len()>1024 { return Err("KB book count bounds"); }
    for (book,rows) in batches {
        if !books.insert(book.to_ascii_lowercase()) { return Err("duplicate KB book"); }
        if rows.len()>MAX_NODES-names.len() { return Err("KB node budget"); }
        let (local,relations) = kb_graph(book,rows)?;
        if relations.len()>MAX_EDGES-edges.len() { return Err("KB edge budget"); }
        let offset = names.len();
        roots.push(offset);
        for name in local {
            if !identities.insert(name.clone()) { return Err("duplicate KB identity"); }
            names.push(name);
        }
        edges.extend(relations.into_iter().map(|(a,b)|(offset+a,offset+b)));
    }
    Ok((names,edges,roots))
}

pub(crate) fn run_kb_multi_cycle(db: &crate::mysql::Mysql, approval: &CycleApproval,
    generation: u64, selections: &[(&str,&str)], limit: usize)
    -> Result<CycleReport, &'static str> {
    if !approval.is_approved() { return Err("cycle not approved"); }
    validate_kb_selections(selections)?;
    let batches = db.deputy_kb_rows_multi(selections).map_err(|_| "KB batch read failed")?;
    let (names,edges,roots) = kb_multi_graph(&batches)?;
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let relations: Vec<(&str,&str)> = edges.iter().map(|&(a,b)|(refs[a],refs[b])).collect();
    run_governed_evidence_cycle(approval,generation,&refs,&relations,&roots,limit)
}

#[cfg(test)]
mod multi_book_tests {
    use super::*;
    fn book(id: &str) -> (String,Vec<KbRow>) {
        (id.into(),vec![
            ("book".into(),id.into(),"".into(),"".into(),"".into()),
            ("chapter".into(),"shared".into(),"book".into(),id.into(),"".into()),
        ])
    }
    #[test]
    fn multi_book_forest_contract() {
        let (names,edges,roots) = kb_multi_graph(&[book("a"),book("b")]).unwrap();
        assert_eq!(roots,vec![0,2]);
        assert_eq!(edges,vec![(0,1),(2,3)]);
        assert_ne!(names[1],names[3]);
        assert!(kb_multi_graph(&[book("a"),book("a")]).is_err());
        let mut invalid = book("b");
        invalid.1[1].3 = "a".into();
        assert!(kb_multi_graph(&[book("a"),invalid]).is_err());
        assert!(validate_kb_selections(&[("a","x"),("A","y")]).is_err());
        assert!(validate_kb_selections(&[]).is_err());
    }
}

enum SkillAdminAction {
    Lifecycle(crate::kernel::evidence::identity::EvidenceIdentity,String),
    Feedback(crate::kernel::evidence::identity::EvidenceIdentity,bool),
}
fn parse_skill_admin(root:&crate::json::Json,approval:&CycleApproval)->Result<SkillAdminAction,&'static str>{
    use crate::kernel::evidence::identity::EvidenceIdentity;
    if !approval.is_approved(){return Err("cycle approval required");}
    let id=EvidenceIdentity::from_hex(root.get_str("skill_id").ok_or("skill id required")?).map_err(|_|"invalid skill id")?;
    match root.get_str("action"){
        Some("skill_lifecycle")=>{
            let state=root.get_str("next_state").ok_or("state required")?;
            if !matches!(state,"active"|"needs_review")||root.get("succeeded").is_some(){return Err("invalid lifecycle fields");}
            Ok(SkillAdminAction::Lifecycle(id,state.to_owned()))
        }
        Some("skill_feedback")=>{
            if root.get("next_state").is_some(){return Err("invalid feedback fields");}
            Ok(SkillAdminAction::Feedback(id,root.get_bool("succeeded").ok_or("boolean outcome required")?))
        }
        _=>Err("unknown skill action")
    }
}
pub(crate) fn run_skill_admin(db:&crate::mysql::Mysql,approval:&CycleApproval,root:&crate::json::Json)->Result<String,&'static str>{
    let changed=match parse_skill_admin(root,approval)?{
        SkillAdminAction::Lifecycle(id,state)=>db.transition_skill_lifecycle(approval,&id,&state),
        SkillAdminAction::Feedback(id,succeeded)=>db.record_skill_runtime_outcome(approval,&id,succeeded),
    }.map_err(|_|"skill action rejected")?;
    if !changed{return Err("skill not found");}
    typed_synthesis::persisted_governed_skill_library_json(db)
}
#[test]
fn opt12_3_skill_admin_contract(){
    let mut approval=CycleApproval{teacher_authorized:true,kb_evidence_verified:true,validation_approved:true,experiment_approved:true};
    let id="a".repeat(128);
    let parse=|action:&str,fields:&str|crate::json::Json::parse(&format!(r#"{{"action":"{}","skill_id":"{}",{}}}"#,action,id,fields)).unwrap();
    assert!(parse_skill_admin(&parse("skill_lifecycle",r#""next_state":"active""#),&approval).is_ok());
    assert!(parse_skill_admin(&parse("skill_lifecycle",r#""next_state":"pending_review""#),&approval).is_err());
    assert!(parse_skill_admin(&parse("skill_feedback",r#""succeeded":false"#),&approval).is_ok());
    assert!(parse_skill_admin(&parse("skill_feedback",r#""succeeded":"false""#),&approval).is_err());
    approval.validation_approved=false;
    assert!(parse_skill_admin(&parse("skill_feedback",r#""succeeded":true"#),&approval).is_err());
}
