//! Metrics' reads as operations of the gate (`metrics.metric.value`, `.series`, `.impact`), against a real PostgreSQL
//! (`FERRUM_METRICS_OPERATIONS_TEST_DATABASE_URL`, emptied first): what people, the builder's tiles, processes and
//! agents over MCP all call, with the caller's own rights, writing nothing.

use ferrum_kernel::capability::Invocation;
use ferrum_kernel::{Ctx, Error, Kernel};
use ferrum_testkit::{Kit, Workspace, app, database, dec, obj, refused, run, uid};
use serde_json::{Value, json};
use tokio::sync::OnceCell;
use uuid::Uuid;

static KIT: OnceCell<Kit> = OnceCell::const_new();

async fn kit() -> &'static Kit {
    KIT.get_or_init(|| async {
        Kit::boot(&database("FERRUM_METRICS_OPERATIONS_TEST_DATABASE_URL"), &[app!("studio", ferrum_studio), app!("metrics", ferrum_app_metrics)]).await
    })
    .await
}

struct Shop {
    ws: Workspace,
    author: Ctx,
    steward: Ctx,
    rep1: Ctx,
    rep2: Ctx,
    customers: Uuid,
}

impl Shop {
    fn k(&self) -> &Kernel {
        &self.ws.k
    }

    /// `metrics.metric.<op>` on `id` as `who`, through the gate.
    async fn op(&self, who: &Ctx, op: &str, id: Uuid, params: Value) -> Result<Value, Error> {
        // The gate takes an action's parameters as an object, an empty one when it asks for none.
        let params = if params.is_null() { json!({}) } else { params };
        let input = json!({"id": id.to_string(), "params": params});
        self.k().invoke(who, Invocation::new(format!("metrics.metric.{op}"), input)).await.map(|r| r.result)
    }

    /// One of Metrics' endpoints as `who`.
    async fn site(&self, who: &Ctx, path: &str, query: Value) -> Result<Value, Error> {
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
        Ok(serde_json::from_slice(&site.handle(self.k(), req).await?.body).unwrap())
    }
}

async fn shop(slug: &str) -> Shop {
    let ws = kit().await.workspace(slug, &["metrics", "parties", "studio"], json!({"timezone": "UTC"})).await;
    let k = ws.k.clone();
    let rule = |p: Value| serde_json::from_value::<ferrum_meta::PermissionDef>(p).unwrap();
    k.set_role_permission(&ws.admin, "Sales Rep", &rule(json!({"entity": "Customer", "read": true, "create": true, "if_owner": true}))).await.unwrap();
    let person = |who: &str| format!("{who}@{slug}.test");
    let author = ws.user(&person("author"), &["Metric Author", "Sales Rep"]).await;
    let steward = ws.user(&person("steward"), &["Data Steward", "Sales Rep"]).await;
    let rep1 = ws.user(&person("rep1"), &["Metric Reader", "Sales Rep"]).await;
    let rep2 = ws.user(&person("rep2"), &["Metric Reader", "Sales Rep"]).await;
    for (who, name) in [(&rep1, "Acme"), (&rep1, "Globex"), (&rep2, "Initech")] {
        k.insert(who, "Customer", obj(json!({"customer_name": name}))).await.unwrap();
    }
    let def = json!({"entity": "Customer", "measures": [{"fn": "count"}]});
    let customers = uid(&k
        .insert(&author, "Metric", obj(json!({"metric_name": "Customers", "unit": "customers", "definition": def, "series_by": "created_at"})))
        .await
        .unwrap());
    k.run_action(&steward, "Metric", customers, "certify", Value::Null).await.unwrap();
    Shop { ws, author, steward, rep1, rep2, customers }
}

#[test]
fn value_is_a_query_capability() {
    run(async {
        let s = shop("query").await;
        for op in ["value", "series", "impact"] {
            let cap = s.k().capability(&s.rep1, &format!("metrics.metric.{op}")).unwrap_or_else(|e| panic!("{op}: {e:?}"));
            assert_eq!(format!("{:?}", cap.effect), "Query", "{op}");
        }
        // Asked without an effect key, as a read is.
        assert!(s.op(&s.rep1, "value", s.customers, Value::Null).await.is_ok());
    });
}

#[test]
fn value_reads_with_the_callers_rights() {
    run(async {
        let s = shop("rights").await;
        let v = |r: Value| dec(&r["value"]);
        assert_eq!(v(s.op(&s.rep1, "value", s.customers, Value::Null).await.unwrap()), 2.into(), "the two she made");
        assert_eq!(v(s.op(&s.rep2, "value", s.customers, Value::Null).await.unwrap()), 1.into(), "the one he made");
        let r = s.op(&s.rep1, "value", s.customers, Value::Null).await.unwrap();
        assert_eq!((r["certified"].as_bool(), r["unit"].as_str(), r["lineage"].as_str()), (Some(true), Some("customers"), Some("Customer")));
        assert_eq!(s.ws.k.list(&s.ws.admin, "MetricSnapshot", &Default::default()).await.unwrap().rows.len(), 0, "nothing kept: a read writes nothing");
    });
}

#[test]
fn draft_value_only_for_its_owner() {
    run(async {
        let s = shop("draft").await;
        let def = json!({"entity": "Customer", "measures": [{"fn": "count"}]});
        let draft = uid(&s.k().insert(&s.author, "Metric", obj(json!({"metric_name": "Drafted", "definition": def}))).await.unwrap());
        assert!(s.op(&s.author, "value", draft, Value::Null).await.is_ok(), "its owner tries it");
        let other = s.ws.user("author2@draft.test", &["Metric Author", "Sales Rep"]).await;
        refused(s.op(&other, "value", draft, Value::Null).await, "not found", "");
        refused(s.op(&s.rep1, "value", draft, Value::Null).await, "not found", "");
    });
}

#[test]
fn deprecated_value_names_its_replacement() {
    run(async {
        let s = shop("old").await;
        let def = json!({"entity": "Customer", "measures": [{"fn": "count"}]});
        let all = uid(&s.k().insert(&s.author, "Metric", obj(json!({"metric_name": "All customers", "definition": def}))).await.unwrap());
        s.k().run_action(&s.steward, "Metric", all, "certify", Value::Null).await.unwrap();
        s.k().run_action(&s.steward, "Metric", s.customers, "deprecate", json!({"replaced_by": all.to_string()})).await.unwrap();
        refused(s.op(&s.author, "value", s.customers, Value::Null).await, "invalid", "deprecated: read All customers instead");
    });
}

#[test]
fn series_matches_the_endpoint() {
    run(async {
        let s = shop("series").await;
        let through = s.op(&s.rep1, "series", s.customers, json!({"bucket": "month", "periods": 3})).await.unwrap();
        let site = s.site(&s.rep1, "/series", json!({"metric": "Customers", "bucket": "month", "periods": "3"})).await.unwrap();
        assert_eq!(through["points"], site["points"]);
        assert_eq!(through["points"].as_array().map(Vec::len), Some(3));
        assert_eq!(through["points"][2]["partial"], true, "the current month is so far");
    });
}

#[test]
fn impact_through_the_gate_names_only_readable_metrics() {
    run(async {
        let s = shop("reach").await;
        s.k().insert(&s.author, "Metric", obj(json!({"metric_name": "Customers twice", "formula": "[Customers] * 2"}))).await.unwrap();
        assert_eq!(s.op(&s.author, "impact", s.customers, Value::Null).await.unwrap()["used_by"], json!(["Customers twice"]));
        assert_eq!(s.op(&s.rep1, "impact", s.customers, Value::Null).await.unwrap()["used_by"], json!([]));
    });
}

/// A query metric's value names the records it counts, as a list opens on them; a composed one names none.
#[test]
fn a_query_metrics_value_says_which_records_it_counts() {
    run(async {
        let s = shop("drill").await;
        let def = json!({"entity": "Customer", "filters": [["customer_type", "=", "Company"]], "measures": [{"fn": "count"}]});
        let companies = uid(&s.k().insert(&s.author, "Metric", obj(json!({"metric_name": "Companies", "definition": def}))).await.unwrap());
        s.k().run_action(&s.steward, "Metric", companies, "certify", Value::Null).await.unwrap();
        let v = s.op(&s.rep1, "value", companies, Value::Null).await.unwrap();
        assert_eq!(v["drill_down"], json!({"entity": "Customer", "filters": [["customer_type", "=", "Company"]]}), "{v}");
        let twice = uid(&s.k().insert(&s.author, "Metric", obj(json!({"metric_name": "Customers twice", "formula": "[Customers] * 2"}))).await.unwrap());
        let v = s.op(&s.author, "value", twice, Value::Null).await.unwrap();
        assert_eq!(v["drill_down"], Value::Null, "a composed metric counts no one list: {v}");
    });
}

impl Shop {
    /// A dashboard of `who`'s own, open to everyone in the workspace.
    async fn dashboard(&self, who: &Ctx, label: &str) -> Uuid {
        uid(&self.k().insert(who, "Dashboard", obj(json!({"label": label, "sharing": "everyone"}))).await.unwrap())
    }

    async fn layout(&self, id: Uuid) -> Vec<Value> {
        let d = self.k().get(&self.ws.admin, "Dashboard", id, false).await.unwrap();
        match d.get("layout") {
            Some(Value::Array(items)) => items.clone(),
            Some(Value::String(t)) if !t.is_empty() => serde_json::from_str(t).unwrap(),
            _ => vec![],
        }
    }

    async fn add(&self, who: &Ctx, metric: Uuid, params: Value) -> Result<Value, Error> {
        self.k().run_action(who, "Metric", metric, "add_to_dashboard", params).await
    }
}

/// A person adds a certified metric to their own dashboard once per view; each viewer of the tile reads it as themselves.
#[test]
fn a_metric_is_added_to_the_callers_own_dashboard_once() {
    run(async {
        let s = shop("board").await;
        let maker = s.ws.user("maker@board.test", &["Metric Reader", "Sales Rep", "Studio User"]).await;
        s.k().insert(&maker, "Customer", obj(json!({"customer_name": "Hooli"}))).await.unwrap();
        let board = s.dashboard(&maker, "Mine").await;
        let r = s.add(&maker, s.customers, json!({"dashboard": board.to_string()})).await.unwrap();
        assert_eq!((r["added"].as_bool(), r["dashboard"].as_str()), (Some(true), Some(board.to_string().as_str())), "{r}");
        let items = s.layout(board).await;
        assert_eq!(items.len(), 1, "{items:?}");
        assert_eq!(
            (items[0]["type"].as_str(), items[0]["capability"].as_str(), items[0]["record"]["metric_name"].as_str(), items[0]["y"].as_i64()),
            (Some("capability"), Some("metrics.metric.value"), Some("Customers"), Some(0))
        );
        assert_eq!(items[0]["i"], r["item"]);
        let again = s.add(&maker, s.customers, json!({"dashboard": board.to_string()})).await.unwrap();
        assert_eq!((again["added"].as_bool(), again["item"].clone()), (Some(false), r["item"].clone()), "already there: {again}");
        assert_eq!(s.layout(board).await.len(), 1, "still one item");
        let series = s.add(&maker, s.customers, json!({"dashboard": board.to_string(), "view": "series"})).await.unwrap();
        assert_eq!(series["added"], true);
        let items = s.layout(board).await;
        let second = items.iter().find(|it| it["i"] == series["item"]).expect("the series item");
        assert_eq!(
            (items.len(), second["y"].as_i64(), second["w"].as_i64(), second["capability"].as_str()),
            (2, Some(2), Some(6), Some("metrics.metric.series"))
        );
        // The tile shows the maker's own figure: what `metrics.metric.value` gives them.
        let read = ferrum_studio::builder::dashboard_read(s.k(), &maker, board, &serde_json::Map::new(), false).await.unwrap();
        let tile = read["items"].as_array().unwrap().iter().find(|it| it["i"] == r["item"]).expect("the tile is read");
        let own = s.op(&maker, "value", s.customers, Value::Null).await.unwrap();
        assert_eq!(tile["widget"]["value"], own["value"], "{tile}");
        assert_eq!(dec(&own["value"]), 1.into(), "the one customer the maker made");
    });
}

/// The access guard: the save is the caller's own, so a member who reads the dashboard but may not change it is refused.
#[test]
fn adding_to_a_dashboard_needs_the_right_to_change_it() {
    run(async {
        let s = shop("notmine").await;
        let maker = s.ws.user("maker@notmine.test", &["Metric Reader", "Studio User"]).await;
        // A member whose role reads every dashboard and changes none (a Studio User's rule is its own dashboards only).
        let rule = serde_json::from_value::<ferrum_meta::PermissionDef>(json!({"entity": "Dashboard", "read": true})).unwrap();
        s.k().set_role_permission(&s.ws.admin, "Dashboard Viewer", &rule).await.unwrap();
        let other = s.ws.user("other@notmine.test", &["Metric Reader", "Dashboard Viewer"]).await;
        let board = s.dashboard(&maker, "Theirs").await;
        assert!(s.k().get(&other, "Dashboard", board, false).await.is_ok(), "the other member reads the dashboard");
        let e = s.add(&other, s.customers, json!({"dashboard": board.to_string()})).await.expect_err("not theirs to change");
        assert!(matches!(e.code(), "forbidden" | "not_found" | "permission_denied"), "{e:?}");
        assert!(s.layout(board).await.is_empty(), "nothing added");
    });
}

#[test]
fn a_shipped_dashboard_is_not_added_to() {
    run(async {
        let s = shop("shipped").await;
        let maker = s.ws.user("maker@shipped.test", &["Metric Reader", "Studio Manager"]).await;
        let board = s.dashboard(&s.ws.admin, "Shipped").await;
        // Made standard as an install makes it: by the system, never through the screens.
        let mut tx = s.k().db.tenant_tx(s.ws.tenant).await.unwrap();
        sqlx::query("update e_dashboard set is_standard = true where tenant_id = $1 and id = $2")
            .bind(s.ws.tenant)
            .bind(board)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        refused(s.add(&maker, s.customers, json!({"dashboard": board.to_string()})).await, "invalid", "copy it");
        assert!(s.layout(board).await.is_empty());
    });
}

#[test]
fn a_draft_metric_is_not_added() {
    run(async {
        let s = shop("draftboard").await;
        let owner = s.ws.user("owner@draftboard.test", &["Metric Author", "Sales Rep", "Studio User"]).await;
        let maker = s.ws.user("maker@draftboard.test", &["Metric Author", "Sales Rep", "Studio User"]).await;
        let board = s.dashboard(&maker, "Mine").await;
        let def = json!({"entity": "Customer", "measures": [{"fn": "count"}]});
        let draft = uid(&s.k().insert(&owner, "Metric", obj(json!({"metric_name": "Drafted", "definition": def}))).await.unwrap());
        // Exactly what `value` says to them.
        let said = s.op(&maker, "value", draft, Value::Null).await.expect_err("a draft is its owner's");
        let e = s.add(&maker, draft, json!({"dashboard": board.to_string()})).await.expect_err("a draft is not added");
        assert_eq!((e.code(), e.to_string()), (said.code(), said.to_string()));
        // Its owner reads it, and still cannot place it: only a certified metric goes on a dashboard.
        let mine = s.dashboard(&owner, "Owner's").await;
        refused(s.add(&owner, draft, json!({"dashboard": mine.to_string()})).await, "invalid", "not certified");
        assert!(s.layout(board).await.is_empty() && s.layout(mine).await.is_empty());
    });
}

/// `snapshot` is declared `permission: read` and writes (docs/registry/read-actions.md, class A): it keeps the presser's
/// own value as theirs and touches nothing that is someone else's; with no Metrics role it is refused.
#[test]
fn snapshot_is_the_pressers_own() {
    run(async {
        let s = shop("snapshot").await;
        let outsider = s.ws.user("outsider@snapshot.test", &["Sales Rep"]).await;
        refused(s.k().run_action(&outsider, "Metric", s.customers, "snapshot", Value::Null).await, "forbidden", "");
        let kept = s.k().run_action(&s.rep1, "Metric", s.customers, "snapshot", Value::Null).await.unwrap();
        assert_eq!(dec(&kept["value"]), 2.into(), "her own count");
        let mine = s.k().list(&s.rep1, "MetricSnapshot", &Default::default()).await.unwrap().rows;
        assert_eq!((mine.len(), mine[0]["read_by"].as_str()), (1, Some("rep1@snapshot.test")), "kept as hers");
        assert_eq!(s.k().list(&s.rep2, "MetricSnapshot", &Default::default()).await.unwrap().rows.len(), 0, "and hers alone");
        assert_eq!(s.k().list(&outsider, "MetricSnapshot", &Default::default()).await.map(|l| l.rows.len()).unwrap_or(0), 0);
    });
}
