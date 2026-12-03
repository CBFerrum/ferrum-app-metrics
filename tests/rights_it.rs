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

// ───────────────────────────── a metric broken down by a declared dimension ─────────────────────────────

impl Shop {
    /// Deals posted in June by `who`: (customer, region, amount).
    async fn june(&self, who: &Ctx, deals: &[(&str, Option<&str>, &str)]) {
        for (customer, region, amount) in deals {
            let deal = obj(json!({"customer": customer, "region": region, "amount": amount, "currency": self.usd.to_string(), "posted_on": "2026-06-15"}));
            self.k().insert(who, "Deal", deal).await.unwrap();
        }
    }

    /// The June deals' worth, broken down by `dimensions`, certified.
    async fn june_worth(&self, dimensions: &str) -> Uuid {
        let def = json!({"entity": "Deal", "filters": [["posted_on", ">=", "2026-06-01"]], "measures": [{"fn": "sum", "field": "amount"}]});
        self.metric("June worth", json!({"definition": def, "dimensions": dimensions})).await
    }
}

type Row = (Value, String, rust_decimal::Decimal);

/// One row as a breakdown answers it: its key, its label, its value.
fn row(key: Value, label: &str, value: i64) -> Row {
    (key, label.to_string(), value.into())
}

/// `(key, label, value)` of each row of a breakdown.
fn rows(b: &Value) -> Vec<Row> {
    b["rows"].as_array().unwrap().iter().map(|r| (r["key"].clone(), r["label"].as_str().unwrap().to_string(), dec(&r["value"]))).collect()
}

#[test]
fn a_metric_is_broken_down_by_a_declared_dimension() {
    run(async {
        let s = shop("bydim").await;
        s.june(
            &s.finance,
            &[("T1", Some("North"), "100"), ("T2", Some("North"), "50"), ("T3", Some("South"), "70"), ("T4", Some("East"), "5"), ("T5", None, "10")],
        )
        .await;
        let m = s.june_worth("region").await;
        let b = s.op(&s.finance, "breakdown", m, json!({"by": "region", "top": 2})).await.unwrap();
        assert_eq!(rows(&b), vec![row(json!("North"), "North", 150), row(json!("South"), "South", 70)], "{b}");
        assert_eq!(dec(&b["others"]), 15.into(), "East and the deal with no region: {b}");
        assert_eq!((b["metric"].as_str(), b["by"].as_str()), (Some("June worth"), Some("region")));
        let low = s.op(&s.finance, "breakdown", m, json!({"by": "region", "order": "asc", "top": 1})).await.unwrap();
        assert_eq!(rows(&low), vec![row(json!("East"), "East", 5)], "{low}");
        // More than fifty is fifty: all four values, nothing outside them.
        let all = s.op(&s.finance, "breakdown", m, json!({"by": "region", "top": 500})).await.unwrap();
        assert_eq!(rows(&all).len(), 4, "{all}");
        assert!(rows(&all).contains(&row(Value::Null, "(none)", 10)), "a deal with no region is its own row: {all}");
        assert_eq!(all["others"], Value::Null);
    });
}

#[test]
fn a_breakdown_by_a_link_names_the_record() {
    run(async {
        let s = shop("bylink").await;
        s.june(&s.finance, &[("T1", Some("North"), "100")]).await;
        let m = s.june_worth("currency").await;
        let b = s.op(&s.finance, "breakdown", m, json!({"by": "currency"})).await.unwrap();
        assert_eq!(rows(&b), vec![row(json!(s.usd.to_string()), "USD", 100)], "its key the record's id, its label the record's title: {b}");
    });
}

#[test]
fn breakdown_by_an_undeclared_field_is_refused_naming_the_ones_there_are() {
    run(async {
        let s = shop("undeclared").await;
        let m = s.june_worth("region").await;
        refused(s.op(&s.finance, "breakdown", m, json!({"by": "customer"})).await, "invalid", "June worth is broken down by: region");
        let none = s.metric("Deals", json!({"definition": {"entity": "Deal", "measures": [{"fn": "count"}]}})).await;
        refused(s.op(&s.finance, "breakdown", none, json!({"by": "region"})).await, "invalid", "its steward declared none");
    });
}

#[test]
fn a_composed_or_converted_metric_has_no_breakdown() {
    run(async {
        let s = shop("nobreak").await;
        s.metric("Pipeline", json!({"definition": {"entity": "Deal", "measures": [{"fn": "sum", "field": "amount"}]}})).await;
        let twice = s.metric("Pipeline twice", json!({"formula": "[Pipeline] * 2"})).await;
        refused(s.op(&s.finance, "breakdown", twice, json!({"by": "region"})).await, "invalid", "Pipeline twice has no breakdown");
        let converted = s
            .metric(
                "Pipeline in dollars",
                json!({"definition": {"entity": "Deal", "measures": [{"fn": "sum", "field": "amount"}]}, "convert_to": s.usd.to_string(),
                       "currency_field": "currency", "rate_date_field": "posted_on"}),
            )
            .await;
        refused(s.op(&s.finance, "breakdown", converted, json!({"by": "region"})).await, "invalid", "Pipeline in dollars has no breakdown");
        // Nor are dimensions declared on one.
        let e = s.k().update(&s.author, "Metric", converted, obj(json!({"dimensions": "region"})), None).await;
        refused(e, "invalid", "only a metric defined by one query in one currency has dimensions");
    });
}

#[test]
fn changing_dimensions_makes_a_certified_metric_a_draft() {
    run(async {
        let s = shop("redraft").await;
        let plain = s.metric("Deals", json!({"definition": {"entity": "Deal", "measures": [{"fn": "count"}]}})).await;
        let before = s.k().get(&s.ws.admin, "Metric", plain, false).await.unwrap();
        // Saved with nothing of its meaning changed: still certified, the same hash as before dimensions existed.
        s.k().update(&s.author, "Metric", plain, obj(json!({"description": "Every deal"})), None).await.unwrap();
        let after = s.k().get(&s.ws.admin, "Metric", plain, false).await.unwrap();
        assert_eq!((after["status"].as_str(), after["certified_hash"].clone()), (Some("Certified"), before["certified_hash"].clone()));
        let m = s.june_worth("region").await;
        s.k().update(&s.author, "Metric", m, obj(json!({"dimensions": "region, currency"})), None).await.unwrap();
        let d = s.k().get(&s.ws.admin, "Metric", m, false).await.unwrap();
        assert_eq!(d["status"], "Draft", "{d:?}");
        assert!(d.get("certified_hash").is_none_or(Value::is_null), "{d:?}");
        // Certified again with them: kept each once, in order.
        s.k().run_action(&s.steward, "Metric", m, "certify", Value::Null).await.unwrap();
        s.k().update(&s.author, "Metric", m, obj(json!({"dimensions": " region ,currency, region"})), None).await.unwrap();
        let d = s.k().get(&s.ws.admin, "Metric", m, false).await.unwrap();
        assert_eq!((d["dimensions"].as_str(), d["status"].as_str()), (Some("region, currency"), Some("Certified")), "the same list, written again: {d:?}");
    });
}

/// The access guard of the breakdown: each reader's rows are what their own rights count, and a dimension they may not
/// read is refused, never answered.
#[test]
fn a_breakdown_counts_only_what_the_caller_reads() {
    run(async {
        let s = shop("ownrows").await;
        let rule = serde_json::from_value::<ferrum_meta::PermissionDef>(
            json!({"entity": "Deal", "read": true, "create": true, "if_owner": true, "read_groups": ["finance"], "write_groups": ["finance"]}),
        )
        .unwrap();
        s.k().set_role_permission(&s.ws.admin, "Own Deals", &rule).await.unwrap();
        let own = s.ws.user("own@ownrows.test", &["Metric Reader", "Own Deals"]).await;
        s.june(&s.finance, &[("T1", Some("North"), "100"), ("T2", Some("South"), "70")]).await;
        s.june(&own, &[("T9", Some("South"), "30")]).await;
        let m = s.june_worth("region").await;
        let theirs = s.op(&own, "breakdown", m, json!({"by": "region"})).await.unwrap();
        assert_eq!(rows(&theirs), vec![row(json!("South"), "South", 30)], "their own deal alone: {theirs}");
        assert_eq!(dec(&s.op(&own, "value", m, json!({})).await.unwrap()["value"]), 30.into(), "and that is their whole figure");
        assert_eq!(rows(&s.op(&s.finance, "breakdown", m, json!({"by": "region"})).await.unwrap()).len(), 2, "finance reads every deal");
        // A count the rep reads, by a dimension in the finance group they do not.
        let def = json!({"entity": "Deal", "measures": [{"fn": "count"}]});
        let count = s.metric("Deals", json!({"definition": def, "dimensions": "region, currency"})).await;
        assert!(s.op(&s.rep, "breakdown", count, json!({"by": "region"})).await.is_ok());
        refused(s.op(&s.rep, "breakdown", count, json!({"by": "currency"})).await, "forbidden", "Currency of Deal");
    });
}
