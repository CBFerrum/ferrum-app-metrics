//! Metrics followed. A person follows a certified metric, daily, weekly or monthly; upkeep reads it
//! for them with their own rights on the workspace's day it is due, keeps that as a value, and tells
//! them the way they chose for `metrics.digest`. A metric deprecated since is said so once, naming
//! what replaces it, and is no longer delivered; one back in draft waits until it is certified
//! again.

use crate::metric::value;
use crate::obj;
use async_trait::async_trait;
use chrono::{NaiveDate, Utc};
use ferrum_domain::util::{d, elevated, id, money, s};
use ferrum_kernel::{Ctx, Doc, DocHook, Error, HookCtx, Kernel, Result, Tx, notify};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use std::time::Instant;
use uuid::Uuid;

/// Subscriptions delivered in a round, at most.
const PER_ROUND: i64 = 200;
/// Active follows one person may hold.
const MOST_FOLLOWS: i64 = 50;
/// How often an alert may be checked, in minutes.
const MIN_EVERY: i64 = 15;
const MAX_EVERY: i64 = 1440;

pub struct SubscriptionHook;

#[async_trait]
impl DocHook for SubscriptionHook {
    fn name(&self) -> &'static str {
        "metrics.subscription"
    }

    fn fills(&self) -> &'static [&'static str] {
        &["subscriber"]
    }

    async fn before_validate(&self, hc: &mut HookCtx<'_>, doc: &mut Doc) -> Result<()> {
        // A person follows for themselves.
        if !hc.ctx.is_system && !hc.ctx.email.is_empty() {
            doc.insert("subscriber".into(), json!(hc.ctx.email.to_lowercase()));
        }
        Ok(())
    }

    async fn validate_change(&self, hc: &mut HookCtx<'_>, old: Option<&Doc>, doc: &Doc) -> Result<()> {
        let (metric, card) = (id(doc, "metric"), id(doc, "card"));
        match (metric, card) {
            (None, None) => return Err(Error::field("metric", "name a certified metric or a number card to follow")),
            (Some(_), Some(_)) => return Err(Error::field("card", "follow a metric or a number card, not both")),
            _ => {}
        }
        let alert = s(doc, "kind") == Some("Alert");
        if alert {
            if !matches!(s(doc, "condition"), Some("Above" | "Below")) {
                return Err(Error::field("condition", "an alert says whether it is told above or below its limit"));
            }
            if doc.get("limit_value").is_none_or(Value::is_null) {
                return Err(Error::field("limit_value", "an alert has a limit"));
            }
            let every = doc.get("check_every_minutes").and_then(Value::as_i64).unwrap_or(60);
            if !(MIN_EVERY..=MAX_EVERY).contains(&every) {
                return Err(Error::field("check_every_minutes", format!("is {MIN_EVERY} to {MAX_EVERY} minutes")));
            }
        }
        // What is followed is checked when it is first named: a metric that is certified, a card the follower opens.
        if let Some(metric) = metric.filter(|m| old.is_none_or(|o| id(o, "metric") != Some(*m))) {
            let status: Option<Option<String>> = sqlx::query_scalar("select status from e_metric where tenant_id = $1 and id = $2")
                .bind(hc.ctx.tenant)
                .bind(metric)
                .fetch_optional(&mut **hc.tx)
                .await?;
            if status.flatten().as_deref() != Some("Certified") {
                return Err(Error::field("metric", "only a certified metric is followed"));
            }
        }
        if let Some(card) = card.filter(|c| old.is_none_or(|o| id(o, "card") != Some(*c))) {
            ferrum_studio::builder::load(hc.kernel, hc.ctx, "NumberCard", card).await.map_err(|_| Error::field("card", "you cannot open that card"))?;
        }
        let active = doc.get("active").and_then(Value::as_bool).unwrap_or(true);
        if !active {
            return Ok(());
        }
        let me = s(doc, "subscriber").unwrap_or_default();
        // One active follow per person, subject, kind, condition and limit (the unique index holds it against two saves at once).
        let twice: Option<i32> = sqlx::query_scalar(
            "select 1 from e_metric_subscription where tenant_id = $1 and metric is not distinct from $2 and card is not distinct from $3 \
             and lower(subscriber::text) = lower($4) and active and id is distinct from $5 and coalesce(kind, 'Digest') = $6 \
             and coalesce(condition, '') = $7 and coalesce(limit_value, 0) = $8 limit 1",
        )
        .bind(hc.ctx.tenant)
        .bind(metric)
        .bind(card)
        .bind(me)
        .bind(id(doc, "id"))
        .bind(if alert { "Alert" } else { "Digest" })
        .bind(if alert { s(doc, "condition").unwrap_or_default() } else { "" })
        .bind(if alert { d(doc, "limit_value") } else { Decimal::ZERO })
        .fetch_optional(&mut **hc.tx)
        .await?;
        if twice.is_some() {
            return Err(Error::field(if metric.is_some() { "metric" } else { "card" }, "you follow it already"));
        }
        // A person's follows are bounded, so nobody makes the rounds endless. A second save of the same person waits here
        // until the first commits, so two at once cannot both count 49.
        sqlx::query("select pg_advisory_xact_lock(hashtextextended($1, 0))")
            .bind(format!("metrics-follows:{}:{}", hc.ctx.tenant, me.to_lowercase()))
            .execute(&mut **hc.tx)
            .await?;
        let held: i64 = sqlx::query_scalar(
            "select count(*) from e_metric_subscription where tenant_id = $1 and lower(subscriber::text) = lower($2) and active and id is distinct from $3",
        )
        .bind(hc.ctx.tenant)
        .bind(me)
        .bind(id(doc, "id"))
        .fetch_one(&mut **hc.tx)
        .await?;
        if held >= MOST_FOLLOWS {
            return Err(Error::field("metric", format!("you follow {MOST_FOLLOWS} already, the most there are: stop one first")));
        }
        Ok(())
    }

    /// What an alert was checked against changed (its condition, limit or subject): it starts afresh, checked at the next
    /// round, so it tells when the new limit is crossed and not by what it was before.
    async fn after_save(&self, hc: &mut HookCtx<'_>, doc: &Doc, old: Option<&Doc>) -> Result<()> {
        let Some(old) = old else { return Ok(()) };
        let changed = ["kind", "metric", "card", "condition"].iter().any(|f| doc.get(*f).filter(|v| !v.is_null()) != old.get(*f).filter(|v| !v.is_null()))
            || d(doc, "limit_value") != d(old, "limit_value")
            || (!old.get("active").and_then(Value::as_bool).unwrap_or(true) && doc.get("active").and_then(Value::as_bool).unwrap_or(true));
        if changed && s(doc, "kind") == Some("Alert") {
            let record = id(doc, "id").ok_or_else(|| Error::internal("a follow without an id"))?;
            hc.kernel.set_values_tx(&elevated(hc.ctx), hc.tx, "MetricSubscription", record, obj(json!({"state": null, "last_checked_at": null}))).await?;
        }
        Ok(())
    }
}

/// An error as a person reads it, a refused field's message included.
pub(crate) fn said(e: &Error) -> String {
    match e {
        Error::Validation(fields) => fields.iter().map(|f| format!("{}: {}", f.field, f.message)).collect::<Vec<_>>().join("; "),
        other => other.to_string(),
    }
}

/// What a deprecated metric tells whoever follows it, naming what replaces it.
pub(crate) async fn deprecation(k: &Kernel, ctx: &Ctx, metric: &Doc) -> String {
    let name = s(metric, "metric_name").unwrap_or_default();
    let instead = match id(metric, "replaced_by") {
        Some(r) => k.get(ctx, "Metric", r, false).await.ok().and_then(|m| s(&m, "metric_name").map(str::to_string)),
        None => None,
    };
    match instead {
        Some(n) => format!("{name} is deprecated: follow {n} instead"),
        None => format!("{name} is deprecated"),
    }
}

/// What a digest follows.
#[derive(Clone, Copy)]
enum Subject {
    Metric(Uuid),
    Card(Uuid),
}

/// What one subscription's delivery comes to, worked out before anything is written.
enum Outcome {
    /// The follower's value: kept as theirs (a metric's) and told.
    Read { user: Uuid, name: String, metric: Option<Doc>, value: Decimal },
    /// The metric is deprecated since: told once, naming what replaces it, and followed no more.
    Deprecated { user: Uuid, title: String },
    /// A card the follower may no longer open: followed no more.
    Stopped(String),
    /// Why it could not be delivered, kept on the subscription.
    Failed(Error),
}

/// One subscription's delivery worked out for its follower, reading only: each read in a short transaction of its own, and
/// the value (an external metric's from Metrics' engine) with no transaction open.
async fn outcome(k: &Kernel, ctx: &Ctx, subject: Subject, follower: &str) -> Outcome {
    let found = async {
        let mut tx = k.db.tenant_tx(ctx.tenant).await?;
        let user: Option<Uuid> = sqlx::query_scalar("select id from app_user where tenant_id = $1 and is_active and lower(email::text) = lower($2)")
            .bind(ctx.tenant)
            .bind(follower)
            .fetch_optional(&mut *tx)
            .await?;
        tx.commit().await?;
        user.ok_or_else(|| Error::invalid(format!("{follower} is not an active person here")))
    };
    let user = match found.await {
        Ok(user) => user,
        Err(e) => return Outcome::Failed(e),
    };
    let metric_id = match subject {
        Subject::Metric(m) => m,
        Subject::Card(card) => {
            let read = async {
                let reader = k.load_ctx(ctx.tenant, user, None, "metrics.digest".into()).await?;
                crate::alerts::card_value(k, &reader, card).await
            };
            return match read.await {
                Ok((name, value)) => Outcome::Read { user, name, metric: None, value },
                Err(Error::NotFound(_)) => Outcome::Stopped("you may no longer open the card".into()),
                Err(e) => Outcome::Failed(e),
            };
        }
    };
    let metric = match k.get(ctx, "Metric", metric_id, false).await {
        Ok(metric) => metric,
        Err(e) => return Outcome::Failed(e),
    };
    let name = s(&metric, "metric_name").unwrap_or_default().to_string();
    match s(&metric, "status") {
        Some("Certified") => {}
        Some("Deprecated") => return Outcome::Deprecated { user, title: deprecation(k, ctx, &metric).await },
        _ => return Outcome::Failed(Error::invalid(format!("{name} is not certified now: it is delivered again once it is"))),
    }
    let read = async {
        let reader = k.load_ctx(ctx.tenant, user, None, "metrics.digest".into()).await?;
        value(k, &reader, &metric).await
    };
    match read.await {
        Ok(value) => Outcome::Read { user, name, metric: Some(metric), value },
        Err(e) => Outcome::Failed(e),
    }
}

/// The subscription, locked for this runner, when it is still as the round read it (`seen`, when it was last sent):
/// another runner that delivered it since, or holds it now, leaves nothing for this one to do.
async fn claim(tx: &mut Tx, tenant: Uuid, subscription: Uuid, seen: Option<NaiveDate>) -> Result<bool> {
    let held: Option<Uuid> = sqlx::query_scalar(
        "select id from e_metric_subscription where tenant_id = $1 and id = $2 and active and last_sent_on is not distinct from $3 for update skip locked",
    )
    .bind(tenant)
    .bind(subscription)
    .bind(seen)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(held.is_some())
}

/// What `outcome` writes, in the claiming transaction: the follower's value kept (a metric's) and the notice, and what to
/// keep on the subscription.
async fn write(k: &Kernel, ctx: &Ctx, tx: &mut Tx, subject: Subject, follower: &str, today: NaiveDate, outcome: Outcome) -> Result<Value> {
    match outcome {
        Outcome::Read { user, name, metric, value: v } => {
            let (entity, record) = match subject {
                Subject::Metric(m) => ("Metric", m),
                Subject::Card(c) => ("NumberCard", c),
            };
            let mut unit = String::new();
            let mut description = None;
            if let (Some(metric), Subject::Metric(metric_id)) = (&metric, subject) {
                let reader = k.load_ctx(ctx.tenant, user, None, "metrics.digest".into()).await?;
                // Kept as the follower's own value, as one they record themselves is.
                k.insert_tx(
                    &elevated(&reader),
                    tx,
                    "MetricSnapshot",
                    obj(json!({"metric": metric_id.to_string(), "value": money(v), "read_by": follower, "read_at": Utc::now().to_rfc3339(),
                               "certified_hash": s(metric, "certified_hash"), "definition": crate::metric::meaning(metric)})),
                )
                .await?;
                unit = s(metric, "unit").map(|u| format!(" {u}")).unwrap_or_default();
                description = s(metric, "description");
            }
            let title = format!("{name}: {}{unit}", v.normalize());
            notify::send_kind(tx, ctx.tenant, user, "metrics.digest", "inapp", &title, description, Some(entity), Some(record)).await?;
            Ok(json!({"last_sent_on": today.to_string(), "last_value": money(v), "last_error": null}))
        }
        Outcome::Deprecated { user, title } => {
            let record = match subject {
                Subject::Metric(m) => Some(m),
                Subject::Card(_) => None,
            };
            notify::send_kind(tx, ctx.tenant, user, "metrics.digest", "inapp", &title, None, Some("Metric"), record).await?;
            Ok(json!({"last_sent_on": today.to_string(), "active": false, "last_error": null}))
        }
        Outcome::Stopped(why) => Ok(json!({"last_sent_on": today.to_string(), "active": false, "last_error": why})),
        Outcome::Failed(e) => Ok(json!({"last_sent_on": today.to_string(), "last_error": said(&e)})),
    }
}

/// A subscription due, as one round read it: its id, metric or card, follower and when it was last sent.
#[doc(hidden)]
pub type Due = (Uuid, Option<Uuid>, Option<Uuid>, Option<String>, Option<NaiveDate>);

/// The digests of `tenant` due on the workspace's day, at most a round's.
#[doc(hidden)]
pub async fn due(k: &Kernel, tenant: Uuid) -> Result<Vec<Due>> {
    let schema = k.registry.schema(tenant).await?;
    let today = Ctx::system(tenant, schema).today();
    let mut tx = k.db.tenant_tx(tenant).await?;
    let due: Vec<Due> = sqlx::query_as(
        "select id, metric, card, subscriber::text, last_sent_on from e_metric_subscription where tenant_id = $1 and active \
         and coalesce(kind, 'Digest') = 'Digest' and (metric is not null or card is not null) \
         and (last_sent_on is null or (frequency = 'Daily' and last_sent_on < $2) or (frequency = 'Weekly' and last_sent_on <= $2 - 7) \
              or (frequency = 'Monthly' and last_sent_on <= ($2 - interval '1 month')::date)) order by id limit $3",
    )
    .bind(tenant)
    .bind(today)
    .bind(PER_ROUND)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(due)
}

/// `due` delivered, each in a transaction of its own, so one that cannot be leaves the others delivered and keeps
/// why. How many were delivered.
#[doc(hidden)]
pub async fn deliver_due(k: &Kernel, tenant: Uuid, due: Vec<Due>, deadline: Instant) -> Result<usize> {
    let schema = k.registry.schema(tenant).await?;
    let ctx = Ctx::system(tenant, schema);
    // The workspace's day, not UTC's.
    let today = ctx.today();
    let mut n = 0;
    for (subscription, metric, card, follower, seen) in due {
        if Instant::now() >= deadline {
            break;
        }
        let Some(subject) = metric.map(Subject::Metric).or(card.map(Subject::Card)) else { continue };
        let follower = follower.unwrap_or_default();
        // Worked out first, with no transaction open; written only by the runner that claims it.
        let done = outcome(k, &ctx, subject, &follower).await;
        let mut tx = k.db.tenant_tx(tenant).await?;
        if !claim(&mut tx, tenant, subscription, seen).await? {
            tx.rollback().await?;
            continue;
        }
        let kept = match write(k, &ctx, &mut tx, subject, &follower, today, done).await {
            Ok(kept) => kept,
            Err(e) => {
                tx.rollback().await?;
                tx = k.db.tenant_tx(tenant).await?;
                if !claim(&mut tx, tenant, subscription, seen).await? {
                    tx.rollback().await?;
                    continue;
                }
                json!({"last_sent_on": today.to_string(), "last_error": said(&e)})
            }
        };
        k.set_values_tx(&ctx, &mut tx, "MetricSubscription", subscription, obj(kept)).await?;
        tx.commit().await?;
        n += 1;
    }
    Ok(n)
}

/// A workspace's round: each digest due on its day delivered, within `deadline`. How many were.
pub(crate) async fn deliver(k: &Kernel, tenant: Uuid, deadline: Instant) -> Result<usize> {
    let rows = due(k, tenant).await?;
    deliver_due(k, tenant, rows, deadline).await
}
