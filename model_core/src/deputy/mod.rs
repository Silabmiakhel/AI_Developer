//! Initial Deputy policy configuration. No training engine is enabled.
pub fn settings_json() -> String {
    r#"{"ok":true,"settings":{"enabled":false,"automatic_learning":false,"weight_training":false,"teacher_authorization_required":true,"kb_evidence_required":true,"validation_required":true,"approval_required":true,"persistent_memory_ready":false,"status":"not_configured"}}"#.to_owned()
}

#[cfg(test)]
mod tests {
    #[test]
    fn training_is_disabled_by_default() {
        let json = crate::json::Json::parse(&super::settings_json()).unwrap();
        let settings = json.get("settings").unwrap();
        assert_eq!(settings.get_bool("automatic_learning"), Some(false));
        assert_eq!(settings.get_bool("weight_training"), Some(false));
        assert_eq!(settings.get_bool("validation_required"), Some(true));
    }
}

// Explicit internal experiment hooks only. No request handler calls these.
// Authorization and KB provenance must be verified by the trusted caller.
pub(crate) use crate::kernel::evidence::live_snapshot::{publish_batch, run_experiment};
