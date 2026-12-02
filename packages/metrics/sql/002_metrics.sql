-- A follow is of a metric or a number card, as a digest or an alert: one active follow per person, subject, kind, condition
-- and limit (a person may alert on one figure at several limits, and follow it as well). The first file's index, which
-- held one per person and metric, is replaced; every row it allowed stays allowed by this one.
drop index if exists metrics_follow_once;
create unique index metrics_follow_once on e_metric_subscription -- window: safe, a person's follows are a few rows each and the index replaces one of narrower key, so it builds in moments
  (tenant_id, lower(subscriber::text),
   coalesce(metric, '00000000-0000-0000-0000-000000000000'::uuid), coalesce(card, '00000000-0000-0000-0000-000000000000'::uuid),
   coalesce(kind, 'Digest'), coalesce(condition, ''), coalesce(limit_value, 0)) where active;
-- The alerts a round looks at, the longest unchecked first.
create index if not exists metrics_alert_due on e_metric_subscription -- window: safe, a few rows, built in moments
  (tenant_id, last_checked_at) where active and kind = 'Alert';
