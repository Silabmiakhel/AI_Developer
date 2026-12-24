mod assessment;
mod telemetry;
mod cisc;
mod ccvce;
pub use assessment::{assess, Recommendation};
pub fn observe(r:Recommendation, us:u64) { telemetry::observe(r,us); ccvce::observe(us); }
pub fn status_json()->String { format!("{{\"assessment\":{},\"cisc\":{},\"ccvce\":{}}}",telemetry::status_json(),cisc::status_json(),ccvce::status_json()) }
