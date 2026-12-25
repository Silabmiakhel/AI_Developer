mod admission;
use admission::{unix_now_secs as admission_unix_now_secs,Admission,Permit};
static CHAT:Admission=Admission::new(1);
pub fn admit_chat()->Option<Permit<'static>> {CHAT.try_enter()}
pub fn status_json()->String {CHAT.status_json()}
// Evolution idle-gate inputs (RULE-MADAR-LLM-V2-001): measured here, consumed by
// model_evolution::can_start_gpu_training (active chats must be 0, idle >= minimum).
pub fn unix_now_secs()->u64 {admission_unix_now_secs()}
pub fn active_chats()->u64 {CHAT.active()}
pub fn idle_secs()->u64 {CHAT.idle_secs_at(admission_unix_now_secs())}
pub fn last_activity_unix()->u64 {CHAT.last_activity()}
