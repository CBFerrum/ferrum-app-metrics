//! Follows of metrics and Studio number cards, as digests and as alerts, against a real PostgreSQL
//! (`FERRUM_METRICS_ALERTS_TEST_DATABASE_URL`, emptied first): an alert tells a crossing once however many runners check,
//! each figure is the follower's own, a read that fails changes nothing, and a follow that cannot go on stops, saying why.

use chrono::{Duration as Dur, Utc};
use ferrum_kernel::{Ctx, Error, Kernel};
use ferrum_testkit::{Kit, Workspace, app, database, dec, obj, refused, run, uid};
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::sync::OnceCell;
use uuid::Uuid;

static KIT: OnceCell<Kit> = OnceCell::const_new();

async fn kit() -> &'static Kit {
    KIT.get_or_init(|| async {
        Kit::boot(&database("FERRUM_METRICS_ALERTS_TEST_DATABASE_URL"), &[app!("studio", ferrum_studio), app!("metrics", ferrum_app_metrics)]).await
    })
    .await
}

struct Shop {
    ws: Workspace,
    author: Ctx,
    steward: Ctx,
    /// Made two customers, so counts two.
    rep1: Ctx,
    /// Made one.
    rep2: Ctx,
    /// Reads only the Sales domain's metrics, and counts the customers they made.
    narrow: Ctx,
    customers: Uuid,
    card: Uuid,
}

impl Shop {
    fn k(&self) -> &Kernel {
        &self.ws.k
    }

    /// A follow made by `who`.
    async fn follow(&self, who: &Ctx, body: Value) -> Result<Uuid, Error> {
        self.k().insert(who, "MetricSubscription", obj(body)).await.map(|d| uid(&d))
    }

    async fn alert(&self, who: &Ctx, subject: Value, condition: &str, limit: &str) -> Uuid {
        let mut body = subject;
        body.as_object_mut().unwrap().extend(obj(json!({"kind": "Alert", "condition": condition, "limit_value": limit})));
        self.follow(who, body).await.unwrap_or_else(|e| panic!("alert: {e:?}"))
    }

    /// The alerts of the workspace as of `hours` from now, read by two runners before either writes, each then checking
    /// them. How many each wrote.
    async fn sweep_twice(&self, hours: i64) -> (usize, usize) {
        let due = ferrum_app_metrics::alerts_due(self.k(), self.ws.tenant, Utc::now() + Dur::hours(hours)).await.unwrap();
        let later = Instant::now() + Duration::from_secs(60);
        let a = ferrum_app_metrics::check_alerts_due(self.k(), self.ws.tenant, due.clone(), later).await.unwrap();
        let b = ferrum_app_metrics::check_alerts_due(self.k(), self.ws.tenant, due, later).await.unwrap();
        (a, b)
    }

    async fn sweep(&self, hours: i64) -> usize {
        self.sweep_twice(hours).await.0
    }

    async fn row(&self, id: Uuid) -> Value {
        Value::Object(self.k().get(&self.ws.admin, "MetricSubscription", id, false).await.unwrap())
    }

    /// How many notifications of `kind` `who` has.
    async fn told(&self, who: &Ctx, kind: &str) -> i64 {
        let mut tx = self.k().db.tenant_tx(self.ws.tenant).await.unwrap();
        let n = sqlx::query_scalar("select count(*) from notification where tenant_id = $1 and user_id = $2 and kind = $3")
            .bind(self.ws.tenant)
            .bind(who.user)
            .bind(kind)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        n
    }

    /// The title of `who`'s latest notification of `kind`.
    async fn title(&self, who: &Ctx, kind: &str) -> String {
        let mut tx = self.k().db.tenant_tx(self.ws.tenant).await.unwrap();
        let t = sqlx::query_scalar("select title from notification where tenant_id = $1 and user_id = $2 and kind = $3 order by created_at desc limit 1")
            .bind(self.ws.tenant)
            .bind(who.user)
            .bind(kind)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        t
    }

    async fn customer(&self, who: &Ctx, name: &str) -> Uuid {
        uid(&self.k().insert(who, "Customer", obj(json!({"customer_name": name, "customer_type": "Company"}))).await.unwrap())
    }
}

async fn shop(slug: &str) -> Shop {
    let ws = kit().await.workspace(slug, &["metrics", "parties", "studio"], json!({"timezone": "UTC"})).await;
    let k = ws.k.clone();
    let rule = |p: Value| serde_json::from_value::<ferrum_meta::PermissionDef>(p).unwrap();
    k.set_role_permission(&ws.admin, "Sales Rep", &rule(json!({"entity": "Customer", "read": true, "create": true, "if_owner": true}))).await.unwrap();
    k.set_role_permission(&ws.admin, "Sales Metrics", &rule(json!({"entity": "Metric", "read": true, "where": {"domain": "Sales"}}))).await.unwrap();
    let person = |who: &str| format!("{who}@{slug}.test");
    let author = ws.user(&person("author"), &["Metric Author", "Sales Rep"]).await;
    let steward = ws.user(&person("steward"), &["Data Steward", "Sales Rep"]).await;
    let rep1 = ws.user(&person("rep1"), &["Metric Reader", "Sales Rep"]).await;
    let rep2 = ws.user(&person("rep2"), &["Metric Reader", "Sales Rep"]).await;
    k.set_role_permission(
        &ws.admin,
        "Sales Metrics",
        &rule(json!({"entity": "MetricSubscription", "read": true, "write": true, "create": true, "if_owner": true})),
    )
    .await
    .unwrap();
    let narrow = ws.user(&person("narrow"), &["Sales Metrics", "Sales Rep"]).await;
    let s0 = Shop { ws, author, steward, rep1, rep2, narrow, customers: Uuid::nil(), card: Uuid::nil() };
    for (who, name) in [(&s0.rep1, "Acme"), (&s0.rep1, "Globex"), (&s0.rep2, "Initech"), (&s0.narrow, "Narrow Co")] {
        s0.customer(who, name).await;
    }
    let def = json!({"entity": "Customer", "measures": [{"fn": "count"}]});
    let customers = uid(&k.insert(&s0.author, "Metric", obj(json!({"metric_name": "Customers", "domain": "Sales", "definition": def}))).await.unwrap());
    k.run_action(&s0.steward, "Metric", customers, "certify", Value::Null).await.unwrap();
    // A card of the same count, open to everyone: each reads it as themselves.
    let card =
        uid(&k.insert(&s0.ws.admin, "NumberCard", obj(json!({"label": "Customers card", "spec": def, "format": "int", "sharing": "everyone"}))).await.unwrap());
    Shop { customers, card, ..s0 }
}

#[test]
fn crossing_notifies_once_across_two_runners() {
    run(async {
        let s = shop("once").await;
        let alert = s.alert(&s.rep1, json!({"metric": s.customers}), "Above", "2").await;
        // Two customers: at the limit, not across it.
        assert_eq!(s.sweep(0).await, 1);
        assert_eq!((s.row(alert).await["state"].as_str(), s.told(&s.rep1, "metrics.alert").await), (Some("Inside"), 0));
        s.customer(&s.rep1, "Hooli").await;
        // Two runners read the same alerts due before either writes: one writes, the other finds it checked since.
        assert_eq!(s.sweep_twice(2).await, (1, 0), "only the first runner wrote");
        assert_eq!(s.told(&s.rep1, "metrics.alert").await, 1, "told once");
        let row = s.row(alert).await;
        assert_eq!((row["state"].as_str(), row["last_error"].clone()), (Some("Crossed"), Value::Null));
        assert_eq!(s.title(&s.rep1, "metrics.alert").await, "Customers is above 2: 3");
        assert_eq!(s.told(&s.rep2, "metrics.alert").await, 0, "nobody else is told");
    });
}

#[test]
fn staying_crossed_notifies_nothing_more() {
    run(async {
        let s = shop("stays").await;
        s.customer(&s.rep1, "Hooli").await;
        let alert = s.alert(&s.rep1, json!({"metric": s.customers}), "Above", "2").await;
        assert_eq!(s.sweep(0).await, 1);
        assert_eq!(s.told(&s.rep1, "metrics.alert").await, 1);
        // Checked again two hours on, and once more, still across the limit: nothing more is told.
        assert_eq!(s.sweep(2).await, 1);
        assert_eq!(s.sweep(4).await, 1);
        assert_eq!((s.row(alert).await["state"].as_str(), s.told(&s.rep1, "metrics.alert").await), (Some("Crossed"), 1));
        // Not due again before the minutes it asks for have passed.
        assert_eq!(s.sweep(0).await, 0, "checked a moment ago");
    });
}

#[test]
fn back_inside_rearms() {
    run(async {
        let s = shop("rearm").await;
        let extra = s.customer(&s.rep1, "Hooli").await;
        let alert = s.alert(&s.rep1, json!({"metric": s.customers}), "Above", "2").await;
        s.sweep(0).await;
        assert_eq!(s.told(&s.rep1, "metrics.alert").await, 1);
        s.k().delete(&s.ws.admin, "Customer", extra, None).await.unwrap();
        s.sweep(2).await;
        assert_eq!((s.row(alert).await["state"].as_str(), s.told(&s.rep1, "metrics.alert").await), (Some("Inside"), 1), "back inside: nothing told");
        s.customer(&s.rep1, "Initrode").await;
        s.sweep(4).await;
        assert_eq!((s.row(alert).await["state"].as_str(), s.told(&s.rep1, "metrics.alert").await), (Some("Crossed"), 2), "across again: told again");
    });
}

#[test]
fn below_is_told_when_it_falls_under() {
    run(async {
        let s = shop("below").await;
        let alert = s.alert(&s.rep2, json!({"metric": s.customers}), "Below", "2").await;
        s.sweep(0).await;
        assert_eq!((s.row(alert).await["state"].as_str(), s.told(&s.rep2, "metrics.alert").await), (Some("Crossed"), 1), "one customer is below two");
        assert_eq!(s.title(&s.rep2, "metrics.alert").await, "Customers is below 2: 1");
    });
}

#[test]
fn read_error_keeps_state_and_says_why() {
    run(async {
        let s = shop("failing").await;
        s.customer(&s.rep1, "Hooli").await;
        let alert = s.alert(&s.rep1, json!({"metric": s.customers}), "Above", "2").await;
        s.sweep(0).await;
        assert_eq!(s.row(alert).await["state"], "Crossed");
        // Its definition changes: a draft until certified again, so it cannot be read this time.
        let def = json!({"entity": "Customer", "measures": [{"fn": "count"}], "filters": [["customer_type", "=", "Company"]]});
        s.k().update(&s.author, "Metric", s.customers, obj(json!({"definition": def})), None).await.unwrap();
        s.sweep(2).await;
        let row = s.row(alert).await;
        assert_eq!(row["state"], "Crossed", "a failed read is no crossing and no return: {row}");
        assert_eq!(row["active"], true);
        assert!(row["last_error"].as_str().unwrap().contains("is not certified now"), "{row}");
        assert_eq!(s.told(&s.rep1, "metrics.alert").await, 1, "nothing more told");
        // Certified again, it is read again and the error goes.
        s.k().run_action(&s.steward, "Metric", s.customers, "certify", Value::Null).await.unwrap();
        s.sweep(4).await;
        assert_eq!(s.row(alert).await["last_error"], Value::Null);
    });
}

#[test]
fn a_figure_is_the_followers_own() {
    run(async {
        let s = shop("own").await;
        for (i, name) in ["A", "B", "C"].iter().enumerate() {
            s.customer(&s.rep1, &format!("{name}{i}")).await;
        }
        // The same limit on the same card: rep1 counts five, rep2 one.
        let one = s.alert(&s.rep1, json!({"card": s.card}), "Above", "3").await;
        let two = s.alert(&s.rep2, json!({"card": s.card}), "Above", "3").await;
        assert_eq!(s.sweep(0).await, 2);
        assert_eq!((s.row(one).await["state"].as_str(), s.row(two).await["state"].as_str()), (Some("Crossed"), Some("Inside")));
        assert_eq!(s.title(&s.rep1, "metrics.alert").await, "Customers card is above 3: 5", "rep1's own count");
        assert_eq!((s.told(&s.rep1, "metrics.alert").await, s.told(&s.rep2, "metrics.alert").await), (1, 0));
        assert_eq!(dec(&s.row(two).await["last_value"]), 1.into(), "rep2's figure is rep2's, not the total");
    });
}

#[test]
fn a_metric_followed_is_read_as_the_follower_too() {
    run(async {
        let s = shop("ownmetric").await;
        let a = s.alert(&s.rep1, json!({"metric": s.customers}), "Above", "1").await;
        let b = s.alert(&s.rep2, json!({"metric": s.customers}), "Above", "1").await;
        s.sweep(0).await;
        assert_eq!((s.row(a).await["state"].as_str(), s.row(b).await["state"].as_str()), (Some("Crossed"), Some("Inside")), "two and one, each their own");
    });
}

#[test]
fn card_no_longer_visible_deactivates() {
    run(async {
        let s = shop("hidden").await;
        s.customer(&s.rep1, "Hooli").await;
        let alert = s.alert(&s.rep1, json!({"card": s.card}), "Above", "2").await;
        s.sweep(0).await;
        assert_eq!((s.row(alert).await["state"].as_str(), s.told(&s.rep1, "metrics.alert").await), (Some("Crossed"), 1));
        // The card is made private to its maker: its follower may no longer open it.
        s.k().update(&s.ws.admin, "NumberCard", s.card, obj(json!({"sharing": "private"})), None).await.unwrap();
        s.sweep(2).await;
        let row = s.row(alert).await;
        assert_eq!(row["active"], false, "{row}");
        assert!(row["last_error"].as_str().unwrap().contains("no longer open the card"), "{row}");
        assert_eq!(s.told(&s.rep1, "metrics.alert").await, 1, "and nothing about the card's number was told");
        assert_eq!(s.sweep(4).await, 0, "a stopped alert is not checked");
    });
}

#[test]
fn a_metric_no_longer_readable_stops_its_alert() {
    run(async {
        let s = shop("revoked").await;
        let alert = s.alert(&s.narrow, json!({"metric": s.customers}), "Above", "0").await;
        s.sweep(0).await;
        assert_eq!(s.row(alert).await["state"], "Crossed", "a Sales metric is theirs to read");
        // It moves to Finance, outside their rule: still certified, no longer theirs.
        s.k().update(&s.author, "Metric", s.customers, obj(json!({"domain": "Finance"})), None).await.unwrap();
        s.sweep(2).await;
        let row = s.row(alert).await;
        assert_eq!(row["active"], false, "{row}");
        assert!(row["last_error"].as_str().unwrap().contains("no longer read"), "{row}");
        assert_eq!(s.told(&s.narrow, "metrics.alert").await, 1, "only the crossing before");
    });
}

#[test]
fn a_deprecated_metric_stops_its_alert_naming_what_replaces_it() {
    run(async {
        let s = shop("deprecated").await;
        let def = json!({"entity": "Customer", "measures": [{"fn": "count"}]});
        let all = uid(&s.k().insert(&s.author, "Metric", obj(json!({"metric_name": "All customers", "domain": "Sales", "definition": def}))).await.unwrap());
        s.k().run_action(&s.steward, "Metric", all, "certify", Value::Null).await.unwrap();
        let alert = s.alert(&s.rep1, json!({"metric": s.customers}), "Above", "9").await;
        s.k().run_action(&s.steward, "Metric", s.customers, "deprecate", json!({"replaced_by": all.to_string()})).await.unwrap();
        s.sweep(0).await;
        assert_eq!(s.row(alert).await["active"], false);
        assert_eq!(s.title(&s.rep1, "metrics.alert").await, "Customers is deprecated: follow All customers instead");
    });
}

#[test]
fn a_person_no_longer_active_stops_their_alert() {
    run(async {
        let s = shop("gone").await;
        let alert = s.alert(&s.rep1, json!({"metric": s.customers}), "Above", "0").await;
        let mut tx = s.k().db.tenant_tx(s.ws.tenant).await.unwrap();
        sqlx::query("update app_user set is_active = false where tenant_id = $1 and id = $2")
            .bind(s.ws.tenant)
            .bind(s.rep1.user)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        s.sweep(0).await;
        let row = s.row(alert).await;
        assert_eq!(row["active"], false, "{row}");
        assert!(row["last_error"].as_str().unwrap().contains("not an active person"), "{row}");
    });
}

#[test]
fn a_changed_limit_rearms() {
    run(async {
        let s = shop("limit").await;
        s.customer(&s.rep1, "Hooli").await;
        let alert = s.alert(&s.rep1, json!({"metric": s.customers}), "Above", "2").await;
        s.sweep(0).await;
        assert_eq!((s.row(alert).await["state"].as_str(), s.told(&s.rep1, "metrics.alert").await), (Some("Crossed"), 1));
        // A higher limit: nothing of the old state stands, so it is checked at once and is inside.
        s.k().update(&s.rep1, "MetricSubscription", alert, obj(json!({"limit_value": "10"})), None).await.unwrap();
        let row = s.row(alert).await;
        assert_eq!((row["state"].clone(), row["last_checked_at"].clone()), (Value::Null, Value::Null), "re-armed: {row}");
        assert_eq!(s.sweep(0).await, 1, "due at once");
        assert_eq!(s.row(alert).await["state"], "Inside");
        // A lower one is crossed by the same number: told again.
        s.k().update(&s.rep1, "MetricSubscription", alert, obj(json!({"limit_value": "1"})), None).await.unwrap();
        s.sweep(0).await;
        assert_eq!((s.row(alert).await["state"].as_str(), s.told(&s.rep1, "metrics.alert").await), (Some("Crossed"), 2));
    });
}

#[test]
fn digest_delivered_once_across_two_runners() {
    run(async {
        let s = shop("digests").await;
        s.follow(&s.rep1, json!({"metric": s.customers, "frequency": "Daily"})).await.unwrap();
        s.follow(&s.rep1, json!({"card": s.card, "frequency": "Daily"})).await.unwrap();
        // An alert on the same metric is no digest: it is never delivered as one.
        s.alert(&s.rep1, json!({"metric": s.customers}), "Above", "9").await;
        let due = ferrum_app_metrics::digests_due(s.k(), s.ws.tenant).await.unwrap();
        assert_eq!(due.len(), 2, "the metric's digest and the card's, not the alert");
        let later = Instant::now() + Duration::from_secs(60);
        ferrum_app_metrics::deliver_due(s.k(), s.ws.tenant, due.clone(), later).await.unwrap();
        ferrum_app_metrics::deliver_due(s.k(), s.ws.tenant, due, later).await.unwrap();
        assert_eq!(s.told(&s.rep1, "metrics.digest").await, 2, "told once each");
        let mut tx = s.k().db.tenant_tx(s.ws.tenant).await.unwrap();
        let kept: i64 = sqlx::query_scalar("select count(*) from e_metric_snapshot where tenant_id = $1").bind(s.ws.tenant).fetch_one(&mut *tx).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(kept, 1, "a metric's value is kept, a card's has no metric to be kept under");
    });
}

#[test]
fn a_card_digest_is_the_followers_own_figure() {
    run(async {
        let s = shop("carddigest").await;
        s.follow(&s.rep2, json!({"card": s.card, "frequency": "Daily"})).await.unwrap();
        ferrum_app_metrics::maintenance(s.k(), s.ws.tenant).await.unwrap();
        assert_eq!(s.title(&s.rep2, "metrics.digest").await, "Customers card: 1", "what rep2 counts, not the workspace's three");
    });
}

#[test]
fn fifty_follows_at_most() {
    run(async {
        let s = shop("fifty").await;
        for limit in 1..=50 {
            s.alert(&s.rep1, json!({"metric": s.customers}), "Above", &limit.to_string()).await;
        }
        let e = s.follow(&s.rep1, json!({"metric": s.customers, "kind": "Alert", "condition": "Above", "limit_value": "51"})).await;
        refused(e, "invalid", "you follow 50 already");
        // Somebody else is not held to them, and stopping one makes room.
        s.alert(&s.rep2, json!({"metric": s.customers}), "Above", "1").await;
    });
}

/// Two saves of the same person at once, at 49: the second waits for the first to commit, so the person holds 50.
#[test]
fn two_follows_at_once_at_the_limit_keep_fifty() {
    run(async {
        let s = shop("fiftyrace").await;
        let def = json!({"entity": "Customer", "measures": [{"fn": "count"}]});
        let mut other = Vec::new();
        for name in ["Race one", "Race two"] {
            let m = uid(&s.k().insert(&s.author, "Metric", obj(json!({"metric_name": name, "domain": "Sales", "definition": def}))).await.unwrap());
            s.k().run_action(&s.steward, "Metric", m, "certify", Value::Null).await.unwrap();
            other.push(m);
        }
        for round in 0..10 {
            let email = format!("racer{round}@fiftyrace.test");
            let who = s.ws.user(&email, &["Metric Reader", "Sales Rep"]).await;
            for limit in 1..=49 {
                s.alert(&who, json!({"metric": s.customers}), "Above", &limit.to_string()).await;
            }
            let (a, b) = tokio::join!(s.follow(&who, json!({"metric": other[0]})), s.follow(&who, json!({"metric": other[1]})));
            let (ok, no): (Vec<_>, Vec<_>) = [a, b].into_iter().partition(Result::is_ok);
            assert_eq!((ok.len(), no.len()), (1, 1), "round {round}: one saved, one refused");
            let e = no.into_iter().next().unwrap();
            assert!(format!("{e:?}").contains("the most there are"), "round {round}: {e:?}");
            let mut tx = s.k().db.tenant_tx(s.ws.tenant).await.unwrap();
            let held: i64 = sqlx::query_scalar("select count(*) from e_metric_subscription where tenant_id = $1 and lower(subscriber::text) = $2 and active")
                .bind(s.ws.tenant)
                .bind(&email)
                .fetch_one(&mut *tx)
                .await
                .unwrap();
            tx.commit().await.unwrap();
            assert_eq!(held, 50, "round {round}: fifty, never fifty-one");
        }
    });
}

#[test]
fn follow_needs_metric_or_card_not_both() {
    run(async {
        let s = shop("either").await;
        refused(s.follow(&s.rep1, json!({"frequency": "Daily"})).await, "invalid", "name a certified metric or a number card");
        refused(s.follow(&s.rep1, json!({"metric": s.customers, "card": s.card})).await, "invalid", "not both");
        assert!(s.follow(&s.rep1, json!({"metric": s.customers})).await.is_ok());
    });
}

#[test]
fn an_alert_needs_a_condition_and_a_limit() {
    run(async {
        let s = shop("needs").await;
        refused(s.follow(&s.rep1, json!({"metric": s.customers, "kind": "Alert"})).await, "invalid", "condition");
        refused(s.follow(&s.rep1, json!({"metric": s.customers, "kind": "Alert", "condition": "Above"})).await, "invalid", "limit");
        refused(
            s.follow(&s.rep1, json!({"metric": s.customers, "kind": "Alert", "condition": "Above", "limit_value": "1", "check_every_minutes": 5})).await,
            "invalid",
            "15",
        );
    });
}

#[test]
fn the_same_alert_twice_is_refused_and_another_limit_is_not() {
    run(async {
        let s = shop("twice").await;
        s.alert(&s.rep1, json!({"metric": s.customers}), "Above", "5").await;
        refused(
            s.follow(&s.rep1, json!({"metric": s.customers, "kind": "Alert", "condition": "Above", "limit_value": "5"})).await,
            "invalid",
            "you follow it already",
        );
        s.alert(&s.rep1, json!({"metric": s.customers}), "Above", "6").await;
        s.alert(&s.rep1, json!({"metric": s.customers}), "Below", "5").await;
        // A digest of the same metric beside the alerts, once.
        s.follow(&s.rep1, json!({"metric": s.customers})).await.unwrap();
        refused(s.follow(&s.rep1, json!({"metric": s.customers})).await, "invalid", "you follow it already");
        // Somebody else may follow what rep1 follows.
        s.alert(&s.rep2, json!({"metric": s.customers}), "Above", "5").await;
    });
}

#[test]
fn a_card_the_caller_cannot_open_is_not_followed() {
    run(async {
        let s = shop("secret").await;
        let mine = uid(&s
            .k()
            .insert(
                &s.ws.admin,
                "NumberCard",
                obj(json!({"label": "Admin only", "spec": {"entity": "Customer", "measures": [{"fn": "count"}]}, "format": "int"})),
            )
            .await
            .unwrap());
        refused(s.follow(&s.rep1, json!({"card": mine})).await, "invalid", "you cannot open that card");
        // Nor is an uncertified metric.
        let def = json!({"entity": "Customer", "measures": [{"fn": "count"}]});
        let draft = uid(&s.k().insert(&s.author, "Metric", obj(json!({"metric_name": "Draft", "definition": def}))).await.unwrap());
        refused(s.follow(&s.rep1, json!({"metric": draft})).await, "invalid", "only a certified metric");
    });
}

/// The database holds what the hook checks: past the hook, a second active alert of the same key is refused, one of
/// another limit is not.
#[test]
fn the_index_keys_on_subject_kind_condition_and_limit() {
    run(async {
        let s = shop("index").await;
        let first = s.alert(&s.rep1, json!({"metric": s.customers}), "Above", "5").await;
        let copy = async |limit: &str| -> Result<(), sqlx::Error> {
            let mut tx = s.k().db.tenant_tx(s.ws.tenant).await.unwrap();
            sqlx::query("create temp table f on commit drop as select * from e_metric_subscription where tenant_id = $1 and id = $2")
                .bind(s.ws.tenant)
                .bind(first)
                .execute(&mut *tx)
                .await?;
            sqlx::query("update f set id = gen_random_uuid(), limit_value = $1::text::numeric").bind(limit).execute(&mut *tx).await?;
            sqlx::query("insert into e_metric_subscription select * from f").execute(&mut *tx).await?;
            tx.commit().await.map_err(|e| sqlx::Error::Protocol(e.to_string()))
        };
        let e = copy("5").await.expect_err("the same alert twice");
        assert!(e.to_string().contains("metrics_follow_once"), "{e}");
        copy("6").await.expect("another limit is another alert");
    });
}
