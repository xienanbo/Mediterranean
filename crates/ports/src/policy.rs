use domain::{
    OperationCheckInput, OperationRule, PolicyCheckInput, PolicyDecision, PolicyRule,
};

/// Safety policy engine. Must be synchronous and side-effect free: it is
/// invoked on every programmatic execution and operation path.
///
/// Two rule families share one effect/decision model:
/// - `evaluate` matches shell commands executed on hosts;
/// - `evaluate_operation` matches non-SSH operations (`git`, `jenkins`, ...)
///   against their own regex rules.
pub trait PolicyEngine: Send + Sync {
    fn evaluate(&self, input: &PolicyCheckInput) -> PolicyDecision;
    fn rules(&self) -> Vec<PolicyRule>;
    fn evaluate_operation(&self, input: &OperationCheckInput) -> PolicyDecision;
    fn operation_rules(&self) -> Vec<OperationRule>;
}
