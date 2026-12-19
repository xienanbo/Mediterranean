use domain::DomainEvent;

/// In-process domain event sink. Implementations fan out to UI, alerts, etc.
pub trait EventSink: Send + Sync {
    fn publish(&self, event: DomainEvent);
}
