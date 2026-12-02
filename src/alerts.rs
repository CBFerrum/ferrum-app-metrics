//! Alerts. A person follows a certified metric, or a Studio number card they may open, as an alert: above or below a
//! limit, checked every so many minutes. Upkeep reads the figure for them with their own rights, outside any write
//! transaction, and tells them once each time it crosses the limit; while it stays across, or after it comes back inside
//! and crosses again, only the crossing is told. A figure that cannot be read this time leaves the alert as it was (a
//! failed read is no crossing), saying why; a person no longer active, a metric they may no longer read or a card they
//! may no longer open stops the alert, saying why.
//!
//! One crossing is told once however many runners check: each reads the figure with no transaction open, then claims the
//! alert (`for update skip locked`, where it was last checked when this runner began) and writes the new state and the
//! notice in that one transaction. A runner that finds it checked since writes nothing.

use crate::delivery::{deprecation, said};
use crate::metric::{read, readable_state};
use crate::obj;
use chrono::{DateTime, Utc};
use ferrum_domain::util::{d, elevated, id, money, s};
use ferrum_kernel::{Ctx, Doc, Error, Kernel, Result, Tx, notify};
use rust_decimal::Decimal;
use serde_json::{Value, json};
use std::time::Instant;
use uuid::Uuid;

/// Alerts checked in a round, at most.
const PER_ROUND: i64 = 100;

/// An alert due, as one round read it: its id and when it was last checked.
#[doc(hidden)]
pub type Watch = (Uuid, Option<DateTime<Utc>>);

/// A card's number for `reader`, with the card's label: the card read as the reader, so a card they may not open, or
/// count, gives them nothing.
pub(crate) async fn card_value(k: &Kernel, reader: &Ctx, card: Uuid) -> Result<(String, Decimal)> {
    let doc = ferrum_studio::builder::load(k, reader, "NumberCard", card).await?;
    let label = s(&doc, "label").unwrap_or("this card").to_string();
    let data = ferrum_studio::builder::card_data(k, reader, &doc, &ferrum_studio::builder::Runtime::default(), &[], &serde_json::Map::new()).await?;
    match &data["value"] {
        Value::Null => Err(Error::invalid(format!("{label} has no value now"))),
        v => Ok((label, crate::metric::number(v))),
    }
}

/// What an alert's check comes to, worked out before anything is written.
enum Seen {
    /// The follower's figure now.
    Value { user: Uuid, name: String, value: Decimal, entity: &'static str, record: Uuid },
    /// The alert cannot go on: stopped, saying why, and the follower told when `notice` says something.
    Stopped { user: Option<Uuid>, why: String, notice: Option<String> },
    /// Why the figure could not be read this time: the state stays as it was.
    Failed(Error),
}

/// An alert's figure for its follower, reading only: each read in a short transaction of its own, and the figure with none
/// open.
async fn look(k: &Kernel, ctx: &Ctx, row: &Doc) -> Seen {
    let follower = s(row, "subscriber").unwrap_or_default().to_string();
    let user = async {
        let mut tx = k.db.tenant_tx(ctx.tenant).await?;
        let user: Option<Uuid> = sqlx::query_scalar("select id from app_user where tenant_id = $1 and is_active and lower(email::text) = lower($2)")
            .bind(ctx.tenant)
            .bind(&follower)
            .fetch_optional(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok::<_, Error>(user)
    };
    let user = match user.await {
        Ok(Some(user)) => user,
        Ok(None) => return Seen::Stopped { user: None, why: format!("{follower} is not an active person here"), notice: None },
        Err(e) => return Seen::Failed(e),
    };
    let reader = match k.load_ctx(ctx.tenant, user, None, "metrics.alert".into()).await {
        Ok(r) => r,
        Err(e) => return Seen::Failed(e),
    };
    if let Some(metric_id) = id(row, "metric") {
        let metric = match k.get(ctx, "Metric", metric_id, false).await {
            Ok(m) => m,
            Err(Error::NotFound(_)) => return Seen::Stopped { user: Some(user), why: "the metric is gone".into(), notice: None },
            Err(e) => return Seen::Failed(e),
        };
        let name = s(&metric, "metric_name").unwrap_or_default().to_string();
        match s(&metric, "status") {
            Some("Certified") => match readable_state(k, &reader, "Metric", &metric).await {
                Ok(()) => {}
                Err(Error::NotFound(_) | Error::Forbidden(_)) => {
                    return Seen::Stopped { user: Some(user), why: format!("you may no longer read {name}"), notice: None };
                }
                Err(e) => return Seen::Failed(e),
            },
            Some("Deprecated") => {
                let title = deprecation(k, ctx, &metric).await;
                return Seen::Stopped { user: Some(user), why: title.clone(), notice: Some(title) };
            }
            _ => return Seen::Failed(Error::invalid(format!("{name} is not certified now: it is checked again once it is"))),
        }
        return match read(k, &reader, &metric).await {
            Ok(r) => Seen::Value { user, name, value: r.value, entity: "Metric", record: metric_id },
            Err(e) => Seen::Failed(e),
        };
    }
    let Some(card) = id(row, "card") else {
        return Seen::Stopped { user: Some(user), why: "it follows neither a metric nor a card".into(), notice: None };
    };
    match card_value(k, &reader, card).await {
        Ok((name, value)) => Seen::Value { user, name, value, entity: "NumberCard", record: card },
        Err(Error::NotFound(_)) => Seen::Stopped { user: Some(user), why: "you may no longer open the card".into(), notice: None },
        Err(e) => Seen::Failed(e),
    }
}

/// Whether `value` is across the limit the alert names.
fn crossed(condition: Option<&str>, limit: Decimal, value: Decimal) -> bool {
    match condition {
        Some("Above") => value > limit,
        Some("Below") => value < limit,
        _ => false,
    }
}

/// The alert, locked for this runner, as the round read it (when it was last checked, its condition and limit): its state
/// before. Nothing when another runner checked it since, holds it now, or it was changed.
async fn claim(tx: &mut Tx, tenant: Uuid, alert: Uuid, seen: Option<DateTime<Utc>>, condition: Option<&str>, limit: Decimal) -> Result<Option<Option<String>>> {
    let held: Option<(Option<String>,)> = sqlx::query_as(
        "select state from e_metric_subscription where tenant_id = $1 and id = $2 and active and kind = 'Alert' \
         and last_checked_at is not distinct from $3 and condition is not distinct from $4 and coalesce(limit_value, 0) = $5 for update skip locked",
    )
    .bind(tenant)
    .bind(alert)
    .bind(seen)
    .bind(condition)
    .bind(limit)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(held.map(|(state,)| state))
}

/// The alerts of `tenant` due: never checked, or last checked longer ago than they ask, the longest waiting first.
#[doc(hidden)]
pub async fn due(k: &Kernel, tenant: Uuid, now: DateTime<Utc>) -> Result<Vec<Watch>> {
    let mut tx = k.db.tenant_tx(tenant).await?;
    let due: Vec<Watch> = sqlx::query_as(
        "select id, last_checked_at from e_metric_subscription where tenant_id = $1 and active and kind = 'Alert' \
         and (last_checked_at is null or last_checked_at <= $2 - coalesce(check_every_minutes, 60) * interval '1 minute') \
         order by last_checked_at nulls first, id limit $3",
    )
    .bind(tenant)
    .bind(now)
    .bind(PER_ROUND)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(due)
}

/// One alert checked and written, when this runner is the one to: whether it wrote.
async fn check_one(k: &Kernel, ctx: &Ctx, (alert, seen): Watch) -> Result<bool> {
    let row = match k.get(ctx, "MetricSubscription", alert, false).await {
        Ok(row) => row,
        Err(Error::NotFound(_)) => return Ok(false),
        Err(e) => return Err(e),
    };
    if s(&row, "kind") != Some("Alert") || !row.get("active").and_then(Value::as_bool).unwrap_or(true) {
        return Ok(false);
    }
    let (condition, limit) = (s(&row, "condition").map(str::to_string), d(&row, "limit_value"));
    // Worked out first, with no transaction open; written only by the runner that claims it.
    let looked = look(k, ctx, &row).await;
    let mut tx = k.db.tenant_tx(ctx.tenant).await?;
    let Some(before) = claim(&mut tx, ctx.tenant, alert, seen, condition.as_deref(), limit).await? else {
        tx.rollback().await?;
        return Ok(false);
    };
    let now = Utc::now().to_rfc3339();
    let kept = match looked {
        Seen::Value { user, name, value, entity, record } => {
            let across = crossed(condition.as_deref(), limit, value);
            if across && before.as_deref() != Some("Crossed") {
                let side = if condition.as_deref() == Some("Above") { "above" } else { "below" };
                let title = format!("{name} is {side} {}: {}", limit.normalize(), value.normalize());
                notify::send_kind(&mut tx, ctx.tenant, user, "metrics.alert", "inapp", &title, None, Some(entity), Some(record)).await?;
            }
            json!({"state": if across { "Crossed" } else { "Inside" }, "last_checked_at": now, "last_value": money(value), "last_error": null})
        }
        Seen::Stopped { user, why, notice } => {
            if let (Some(user), Some(title)) = (user, notice) {
                notify::send_kind(&mut tx, ctx.tenant, user, "metrics.alert", "inapp", &title, None, id(&row, "metric").map(|_| "Metric"), id(&row, "metric"))
                    .await?;
            }
            json!({"active": false, "last_checked_at": now, "last_error": why})
        }
        Seen::Failed(e) => json!({"last_checked_at": now, "last_error": said(&e)}),
    };
    k.set_values_tx(&elevated(ctx), &mut tx, "MetricSubscription", alert, obj(kept)).await?;
    tx.commit().await?;
    Ok(true)
}

/// `due` checked, each in a transaction of its own, so one that cannot be leaves the others checked and keeps why. How
/// many were written.
#[doc(hidden)]
pub async fn check_due(k: &Kernel, tenant: Uuid, due: Vec<Watch>, deadline: Instant) -> Result<usize> {
    let schema = k.registry.schema(tenant).await?;
    let ctx = Ctx::system(tenant, schema);
    let mut n = 0;
    for watch in due {
        if Instant::now() >= deadline {
            break;
        }
        if check_one(k, &ctx, watch).await? {
            n += 1;
        }
    }
    Ok(n)
}

/// A workspace's round: each alert due checked, within `deadline`. How many were.
pub(crate) async fn check(k: &Kernel, tenant: Uuid, deadline: Instant) -> Result<usize> {
    let rows = due(k, tenant, Utc::now()).await?;
    check_due(k, tenant, rows, deadline).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn across_is_strictly_beyond_the_limit() {
        let n = |s: &str| s.parse::<Decimal>().unwrap();
        assert!(crossed(Some("Above"), n("10"), n("10.01")));
        assert!(!crossed(Some("Above"), n("10"), n("10")), "at the limit is not across it");
        assert!(crossed(Some("Below"), n("10"), n("9.99")));
        assert!(!crossed(Some("Below"), n("10"), n("10")));
        assert!(!crossed(None, n("10"), n("99")), "no condition, no crossing");
    }
}
