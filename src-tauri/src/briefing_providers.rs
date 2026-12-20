//! Needs-you item providers (plan step 4): a feature adds cards to the Needs-you page by registering a
//! provider here, instead of `needs_you.rs` calling into the feature. Providers run concurrently and
//! their cards are added in registration order.
//!
//! The private layer registers its providers once, lazily, through `crate::private::register_briefings`
//! (the public build's stub registers nothing).

use crate::needs_you::Briefing;
use async_trait::async_trait;
use std::sync::{Arc, Once, RwLock};

#[async_trait]
pub trait BriefingProvider: Send + Sync {
    /// Short name, for logs.
    fn name(&self) -> &str;
    /// This provider's cards right now; empty when it has nothing.
    async fn briefings(&self) -> Vec<Briefing>;
}

static PROVIDERS: RwLock<Vec<Arc<dyn BriefingProvider>>> = RwLock::new(Vec::new());
static DEFAULTS: Once = Once::new();

/// Adds a provider. A second provider with the same name replaces the first.
pub fn register(p: Arc<dyn BriefingProvider>) {
    let mut list = PROVIDERS.write().unwrap();
    if let Some(slot) = list.iter_mut().find(|q| q.name() == p.name()) {
        *slot = p;
    } else {
        list.push(p);
    }
}

fn providers() -> Vec<Arc<dyn BriefingProvider>> {
    DEFAULTS.call_once(crate::private::register_briefings);
    PROVIDERS.read().unwrap().clone()
}

/// Every registered provider's cards, in registration order.
pub async fn collect() -> Vec<Briefing> {
    collect_from(&providers()).await
}

async fn collect_from(list: &[Arc<dyn BriefingProvider>]) -> Vec<Briefing> {
    futures_util::future::join_all(list.iter().map(|p| p.briefings())).await.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed(&'static str, usize);
    #[async_trait]
    impl BriefingProvider for Fixed {
        fn name(&self) -> &str {
            self.0
        }
        async fn briefings(&self) -> Vec<Briefing> {
            (0..self.1).map(|i| Briefing { id: format!("{}-{i}", self.0), ..Default::default() }).collect()
        }
    }

    #[tokio::test]
    async fn providers_add_cards_in_order_and_replace_by_name() {
        register(Arc::new(Fixed("test-a", 1)));
        register(Arc::new(Fixed("test-b", 2)));
        register(Arc::new(Fixed("test-a", 2)));
        // Read the registry directly: collect() would also register the private providers, which reach real hosts.
        let list = PROVIDERS.read().unwrap().clone();
        let ids: Vec<String> = collect_from(&list).await.into_iter().map(|b| b.id).filter(|id| id.starts_with("test-")).collect();
        assert_eq!(ids, ["test-a-0", "test-a-1", "test-b-0", "test-b-1"]);
    }
}
