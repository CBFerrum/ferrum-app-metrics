//! Governed analytics (FERRUM-ECOSYSTEM-010) on Studio: metrics and datasets defined once, certified
//! by a steward, kept under change control with their lineage, read with each person's own rights,
//! loaded into a warehouse, and a business glossary.
//!
//! * `metric`: a definition of one measure checked against the records and its author's rights;
//!   certification by a steward who does not own it, undone by a change of definition; values
//!   read with the reader's rights; snapshots kept; deprecation pointing at what replaces it.
//! * `dataset`: a table defined as a Studio query across linked records, governed as a metric is,
//!   its columns kept when it is certified.
//! * `warehouse`: a dataset's rows as CSV or JSON lines, and metrics' kept values since a time, for
//!   a warehouse to load with an API key's rights.
//! * `site`: `/api/app/metrics/value`, a metric's value for whoever asks, and the warehouse feed.
//! * `delivery`: certified metrics, and Studio number cards, delivered to whoever follows them, daily, weekly or monthly,
//!   read with their own rights and kept as values.
//! * `alerts`: a follower told, once each time, when a metric or a card they follow crosses a limit they set.
//! * `wren`: a Wren semantic model reviewed against the metrics defined here, its accepted measures
//!   brought in as drafts; never a second authority, never an approximation.
//! * `engine`: metrics read from external datasets through a Wren semantic model, asked of Metrics' engine
//!   (the service in `engine/`) with what each reader may see of each dataset, and said to be stale when
//!   their data is older than their source allows.
//!
//! This app's own design; no code was copied (docs/PROVENANCE.md). Hooks are registered per entity,
//! so a workspace without the `metrics` package never runs them.

mod alerts;
mod dataset;
mod delivery;
mod engine;
mod keys;
mod metric;
mod site;
mod warehouse;
mod wren;

use ferrum_domain::reports::ReportSource;
use ferrum_kernel::{Doc, HookRegistry, Kernel, Result};
use serde_json::Value;
use std::sync::Arc;
use uuid::Uuid;

include!(concat!(env!("OUT_DIR"), "/packages.rs"));
include!(concat!(env!("OUT_DIR"), "/ui.rs"));

/// This app's manifest (`app.yaml`).
pub const MANIFEST: &str = include_str!("../app.yaml");

/// This app's metadata packages, embedded at build time.
pub fn packages() -> std::result::Result<Vec<ferrum_meta::Package>, ferrum_meta::MetaError> {
    ferrum_meta::catalog::load_embedded(EMBEDDED)
}

/// Registers this app's document hooks, and its endpoint.
pub fn register(hooks: &mut HookRegistry) {
    keys::remember(hooks.vault());
    hooks
        .register("Metric", Arc::new(metric::MetricHook))
        .register("Dataset", Arc::new(dataset::DatasetHook))
        .register("MetricSubscription", Arc::new(delivery::SubscriptionHook))
        .register("MetricImport", Arc::new(wren::ImportHook))
        .register("ExternalSource", Arc::new(engine::SourceHook));
    hooks.add_site("metrics", Arc::new(site::MetricsSite));
    // The engine's token file, rendered as each engine starts (`ferrum task render service:metrics-engine`).
    hooks.add_companion("metrics-engine", Arc::new(keys::Service));
}

/// Asks the engine as Metrics does (`check` or `query`, with the token its vault carries): its answer. For tests.
#[doc(hidden)]
pub async fn ask_engine(k: &Kernel, path: &str, body: &Value) -> Result<Value> {
    let tenant = body["tenant"].as_str().and_then(|t| t.parse().ok()).unwrap_or_default();
    engine::ask(k, tenant, path, body).await
}

/// This app's reports: none of its own yet.
pub fn reports() -> Vec<Arc<dyn ReportSource>> {
    vec![]
}

/// How long one upkeep call works before it leaves the rest to the next: within the platform's 270 seconds, with room
/// for one engine read already under way (15 s).
const UPKEEP_BUDGET: std::time::Duration = std::time::Duration::from_secs(240);

/// Upkeep, for one workspace: its followed metrics and cards delivered on the day they are due, and its alerts checked.
pub async fn maintenance(k: &Kernel, tenant: Uuid) -> Result<()> {
    let deadline = std::time::Instant::now() + UPKEEP_BUDGET;
    // One kind failing does not stop the other.
    let digests = delivery::deliver(k, tenant, deadline).await;
    let alerts = alerts::check(k, tenant, deadline).await;
    digests.and(alerts).map(|_| ())
}

#[doc(hidden)]
pub use alerts::{Watch, check_due as check_alerts_due, due as alerts_due};
#[doc(hidden)]
pub use delivery::{Due, deliver_due, due as digests_due};

/// A document from JSON.
pub(crate) fn obj(v: Value) -> Doc {
    v.as_object().cloned().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interface_is_a_release_the_platform_takes() {
        let m = ferrum_apps::AppManifest::parse(MANIFEST).expect("app.yaml");
        assert_eq!(m.routes(), vec![("kpis".to_string(), vec![])]);
        let files = UI.iter().map(|(p, b)| (p.to_string(), b.to_vec())).collect();
        let ui = ferrum_apps::ui::prepare("metrics", files).expect("ui/dist is an interface release");
        assert!(UI.iter().any(|(p, _)| *p == "index.html") && !UI.iter().any(|(p, _)| p.starts_with('.')), "{}", ui.digest);
    }

    /// The engine's address is declared under the name the platform's registry moves to Metrics (`app: metrics`), read at
    /// each use; the token itself is no setting, and no secret of the environment goes to it.
    #[test]
    fn its_engine_address_is_a_declared_setting() {
        let m = ferrum_apps::AppManifest::parse(MANIFEST).expect("app.yaml");
        let s: Vec<_> = m.operator_settings.iter().map(|s| (s.key.as_str(), s.env.as_str(), s.applies.as_str(), s.sends.as_deref())).collect();
        assert_eq!(s, [("engine_url", "FERRUM_METRICS_ENGINE_URL", "live", None)]);
    }
}
