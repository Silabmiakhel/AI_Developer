mod admission;
use admission::{Admission,Permit};
static CHAT:Admission=Admission::new(1);
pub fn admit_chat()->Option<Permit<'static>> {CHAT.try_enter()}
pub fn status_json()->String {CHAT.status_json()}
