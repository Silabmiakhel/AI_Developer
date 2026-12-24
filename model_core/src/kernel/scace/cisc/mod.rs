mod calibration;
mod selection;
pub fn status_json()-> &'static str {
    r#"{"mode":"offline_evaluation","calibrated":false,"automatic_budget":false,"early_exit":false}"#
}
