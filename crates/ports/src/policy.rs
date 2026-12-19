use domain::{PolicyCheckInput, PolicyDecision, PolicyRule};

/// Command safety policy engine. Must be synchronous and side-effect free:
/// it is invoked on every programmatic execution path.
pub trait PolicyEngine: Send + Sync {
    fn evaluate(&self, input: &PolicyCheckInput) -> PolicyDecision;
    fn rules(&self) -> Vec<PolicyRule>;
}
