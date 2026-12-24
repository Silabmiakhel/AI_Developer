use super::contracts::{RequestPolicy,Route};
pub fn plan(p: RequestPolicy) -> Route {
    if !p.grounded || p.external_evidence { Route::Reject }
    else if p.candidate_enabled { Route::ReviewedCandidate }
    else { Route::Grounded }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn policy_matrix() {
        for grounded in [false,true] { for external_evidence in [false,true] { for candidate_enabled in [false,true] {
            let route=plan(RequestPolicy{grounded,external_evidence,candidate_enabled});
            assert_eq!(route==Route::Reject,!grounded||external_evidence);
            assert_eq!(route==Route::ReviewedCandidate,grounded&&!external_evidence&&candidate_enabled);
        }}}
    }
}
