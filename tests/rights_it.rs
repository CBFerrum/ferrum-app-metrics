//! A figure shows a field only to someone who may read it on those records (K0-7), against a real PostgreSQL
//! (`FERRUM_METRICS_RIGHTS_TEST_DATABASE_URL`, emptied first). Metrics defines nothing a reader can choose: every field a
//! metric or dataset reads (its definition, `series_by`, `currency_field`, `rate_date_field`) is its author's, compiled for
//! each reader by Studio, which refuses a field that reader cannot read, and refuses it whole: never a figure left short.
//! A deal's `amount`, `currency` and `posted_on` are in the `finance` group, which only a Deal Finance person reads.

use ferrum_kernel::capability::Invocation;
use ferrum_kernel::ctx::Egress;
use ferrum_kernel::{Ctx, Error, Kernel};
use ferrum_meta::{MetaError, Package};
use ferrum_testkit::{App, Kit, Workspace, app, database, dec, obj, refused, run, uid};
use serde_json::{Value, json};
use tokio::sync::OnceCell;
use uuid::Uuid;

/// A small shop of this test's own: deals whose money fields only finance reads.
const DEALS: &[(&str, &str, &str)] = &[
    (
        "deals",
        "package.yaml",
        r#"package: deals
version: 0.1.0
label: Deals
depends: [core]
modules:
  - name: deals
    label: Deals
    icon: store
    order: 91
    items: [Deal]
roles:
  - name: Deal Rep
    description: Sees every deal, but not what it is worth.
    permissions:
      - {entity: Deal, read: true, create: true}
  - name: Deal Finance
    description: Sees every deal and what it is worth.
    permissions:
      - {entity: Deal, read: true, create: true, write: true, read_groups: [finance], write_groups: [finance]}
"#,
    ),
    (
        "deals",
        "entities/deal.yaml",
        r#"- name: Deal
  label: Deal
  kind: master
  module: deals
  fields:
    - {name: customer, type: data, required: true}
    - {name: region, type: data}
    - {name: amount, type: currency, currency: currency, perm_group: finance}
    - {name: currency, type: link, to: Currency, perm_group: finance}
    - {name: posted_on, type: date, perm_group: finance}
"#,
    ),
];

fn deals() -> Result<Vec<Package>, MetaError> {
    ferrum_meta::catalog::load_embedded(DEALS)
}

fn nothing(_: &mut ferrum_kernel::HookRegistry) {}

fn no_reports() -> Vec<std::sync::Arc<dyn ferrum_domain::reports::ReportSource>> {
    vec![]
}

static KIT: OnceCell<Kit> = OnceCell::const_new();

async fn kit() -> &'static Kit {
    KIT.get_or_init(|| async {
        let deals = App { id: "deals", packages: deals, register: nothing, reports: no_reports };
        Kit::boot(&database("FERRUM_METRICS_RIGHTS_TEST_DATABASE_URL"), &[app!("studio", ferrum_studio), app!("metrics", ferrum_app_metrics), deals]).await
    })
    .await
}

struct Shop {
    ws: Workspace,
    author: Ctx,
    steward: Ctx,
    /// Reads deals, and every figure of them but what a deal is worth.
    rep: Ctx,
    /// Reads all of them.
    finance: Ctx,
    usd: Uuid,
}

impl Shop {
    fn k(&self) -> &Kernel {
        &self.ws.k
    }

    /// A certified metric from `body`.
    async fn metric(&self, name: &str, body: Value) -> Uuid {
        let mut doc = obj(body);
        doc.insert("metric_name".into(), json!(name));
        let id = uid(&self.k().insert(&self.author, "Metric", doc).await.unwrap_or_else(|e| panic!("{name}: {e:?}")));
        self.k().run_action(&self.steward, "Metric", id, "certify", Value::Null).await.unwrap();
        id
    }

    async fn op(&self, who: &Ctx, op: &str, id: Uuid, params: Value) -> Result<Value, Error> {
        let input = json!({"id": id.to_string(), "params": params});
        self.k().invoke(who, Invocation::new(format!("metrics.metric.{op}"), input)).await.map(|r| r.result)
    }

    async fn site(&self, who: &Ctx, path: &str, query: Value) -> Result<String, Error> {
        let site = self.k().hooks.site("metrics").expect("metrics' endpoint").clone();
        let req = ferrum_kernel::SiteRequest {
            tenant: who.tenant,
            user: Some(who.clone()),
            method: "GET".into(),
            path: path.into(),
            query: query.as_object().cloned().unwrap_or_default(),
            headers: Default::default(),
            body: vec![],
            client_ip: "203.0.113.9".into(),
        };
        Ok(String::from_utf8_lossy(&site.handle(self.k(), req).await?.body).to_string())
    }
}

async fn shop(slug: &str) -> Shop {
    let ws = kit().await.workspace(slug, &["metrics", "deals", "studio"], json!({"timezone": "UTC"})).await;
    let k = ws.k.clone();
    let person = |who: &str| format!("{who}@{slug}.test");
    let author = ws.user(&person("author"), &["Metric Author", "Deal Finance"]).await;
    let steward = ws.user(&person("steward"), &["Data Steward", "Deal Finance"]).await;
    let rep = ws.user(&person("rep"), &["Metric Reader", "Deal Rep"]).await;
    let finance = ws.user(&person("finance"), &["Metric Reader", "Deal Finance"]).await;
    // A workspace may come with some currencies: the dollar is taken, else added.
    let mut tx = k.db.tenant_tx(ws.tenant).await.unwrap();
    let found = k.find_tx(&ws.admin, &mut tx, "Currency", &[ferrum_kernel::Filter::eq("code", "USD")], None, 1).await.unwrap();
    tx.commit().await.unwrap();
    let usd = match found.first() {
        Some(c) => uid(&c["id"]),
        None => uid(&k.insert(&ws.admin, "Currency", obj(json!({"code": "USD", "currency_name": "US Dollar", "precision": 2}))).await.unwrap()),
    };
    for (customer, amount, day) in [("Acme", "100.00", "2026-03-31"), ("Globex", "250.00", "2026-04-02")] {
        let deal = obj(json!({"customer": customer, "region": "North", "amount": amount, "currency": usd.to_string(), "posted_on": day}));
        k.insert(&finance, "Deal", deal).await.unwrap();
    }
    Shop { ws, author, steward, rep, finance, usd }
}

#[test]
fn a_metric_over_a_field_the_reader_cannot_read_gives_no_value() {
    run(async {
        let s = shop("sum").await;
        let worth = s.metric("Pipeline", json!({"definition": {"entity": "Deal", "measures": [{"fn": "sum", "field": "amount"}]}})).await;
        let count = s.metric("Deals", json!({"definition": {"entity": "Deal", "measures": [{"fn": "count"}]}})).await;
        assert_eq!(dec(&s.op(&s.finance, "value", worth, json!({})).await.unwrap()["value"]), 350.into(), "finance counts what they are worth");
        let said = s.op(&s.rep, "value", worth, json!({})).await;
        refused(said, "forbidden", "you are not permitted to read Amount of Deal");
        assert_eq!(dec(&s.op(&s.rep, "value", count, json!({})).await.unwrap()["value"]), 2.into(), "what the rep may read, they read");
        // Through the endpoint as through the gate.
        refused(s.site(&s.rep, "/value", json!({"metric": "Pipeline"})).await, "forbidden", "Amount of Deal");
    });
}

#[test]
fn a_metric_filtering_on_a_field_the_reader_cannot_read_gives_no_value() {
    run(async {
        let s = shop("filter").await;
        let big = s.metric("Big deals", json!({"definition": {"entity": "Deal", "filters": [["amount", ">", 150]], "measures": [{"fn": "count"}]}})).await;
        assert_eq!(dec(&s.op(&s.finance, "value", big, json!({})).await.unwrap()["value"]), 1.into());
        // A count over a hidden filter would tell the rep which deals are big: refused, not left short.
        refused(s.op(&s.rep, "value", big, json!({})).await, "forbidden", "Amount of Deal");
    });
}

#[test]
fn a_composed_metric_inherits_what_its_parts_refuse() {
    run(async {
        let s = shop("composed").await;
        s.metric("Pipeline", json!({"definition": {"entity": "Deal", "measures": [{"fn": "sum", "field": "amount"}]}})).await;
        let twice = s.metric("Pipeline twice", json!({"formula": "[Pipeline] * 2"})).await;
        assert_eq!(dec(&s.op(&s.finance, "value", twice, json!({})).await.unwrap()["value"]), 700.into());
        refused(s.op(&s.rep, "value", twice, json!({})).await, "forbidden", "Amount of Deal");
    });
}

#[test]
fn a_series_by_an_unreadable_date_is_refused() {
    run(async {
        let s = shop("series").await;
        let by = s.metric("Deals by day", json!({"definition": {"entity": "Deal", "measures": [{"fn": "count"}]}, "series_by": "posted_on"})).await;
        let points = |v: Value| v["points"].as_array().map(Vec::len);
        assert_eq!(points(s.op(&s.finance, "series", by, json!({"bucket": "month", "periods": 12})).await.unwrap()), Some(12));
        refused(s.op(&s.rep, "series", by, json!({"bucket": "month", "periods": 12})).await, "forbidden", "Posted On of Deal");
    });
}

#[test]
fn a_converted_metric_whose_currency_field_is_unreadable_is_refused() {
    run(async {
        let s = shop("convert").await;
        let converted = s
            .metric(
                "Pipeline in dollars",
                json!({"definition": {"entity": "Deal", "measures": [{"fn": "sum", "field": "amount"}]}, "convert_to": s.usd.to_string(),
                       "currency_field": "currency", "rate_date_field": "posted_on"}),
            )
            .await;
        assert_eq!(dec(&s.op(&s.finance, "value", converted, json!({})).await.unwrap()["value"]), 350.into(), "dollars into dollars");
        let said = s.op(&s.rep, "value", converted, json!({})).await;
        assert!(matches!(&said, Err(Error::Forbidden(m)) if m.contains("you are not permitted to read")), "{said:?}");
    });
}

#[test]
fn a_dataset_with_a_column_the_reader_cannot_read_is_refused_whole() {
    run(async {
        let s = shop("dataset").await;
        let def = json!({"entity": "Deal", "fields": [{"field": "customer"}, {"field": "amount"}]});
        let id = uid(&s.k().insert(&s.author, "Dataset", obj(json!({"dataset_name": "Deals with worth", "definition": def}))).await.unwrap());
        s.k().run_action(&s.steward, "Dataset", id, "certify", Value::Null).await.unwrap();
        let csv = s.site(&s.finance, "/dataset", json!({"name": "Deals with worth"})).await.unwrap();
        assert!(csv.contains("Acme") && csv.contains("100"), "finance loads it: {csv}");
        // Not the customers without the amounts: a warehouse loads fixed columns, so the whole is refused.
        refused(s.site(&s.rep, "/dataset", json!({"name": "Deals with worth"})).await, "forbidden", "Amount of Deal");
    });
}

#[test]
fn the_data_policy_reaches_metrics() {
    run(async {
        let s = shop("policy").await;
        let worth = s.metric("Pipeline", json!({"definition": {"entity": "Deal", "measures": [{"fn": "sum", "field": "amount"}]}})).await;
        assert!(s.op(&s.finance, "value", worth, json!({})).await.is_ok());
        // The same person, asking for what goes on to an AI provider that may take no finance field: no value.
        let provider = s.finance.for_provider(Egress::default());
        refused(s.op(&provider, "value", worth, json!({})).await, "forbidden", "Amount of Deal");
        let allowed = s.finance.for_provider(Egress { groups: ["finance".to_string()].into(), ..Default::default() });
        assert_eq!(dec(&s.op(&allowed, "value", worth, json!({})).await.unwrap()["value"]), 350.into(), "and with the group allowed, it is read");
    });
}
