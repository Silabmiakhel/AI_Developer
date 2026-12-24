mod assessment;
mod telemetry;
mod cisc;
pub use assessment::{assess, Recommendation};
pub use telemetry::observe;
pub fn status_json()->String { format!("{{\"assessment\":{},\"cisc\":{}}}",telemetry::status_json(),cisc::status_json()) }
