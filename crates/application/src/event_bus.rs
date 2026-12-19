use domain::DomainEvent;
use ports::EventSink;
use tokio::sync::broadcast;

/// In-process broadcast event bus. Subscribers (UI, alerts, architecture view)
/// can subscribe without the application knowing about them.
#[derive(Clone)]
pub struct EventBus {
    sender: broadcast::Sender<DomainEvent>,
}

impl EventBus {
    pub fn new(capacity: usize) -> Self {
        let (sender, _) = broadcast::channel(capacity);
        Self { sender }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<DomainEvent> {
        self.sender.subscribe()
    }
}

impl EventSink for EventBus {
    fn publish(&self, event: DomainEvent) {
        // No subscribers is a normal situation (e.g. short-lived CLI runs).
        let _ = self.sender.send(event);
    }
}
