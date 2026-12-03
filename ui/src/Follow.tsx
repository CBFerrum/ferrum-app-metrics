// Following a metric from its card: as a digest, or as an alert that tells once each time the figure crosses a limit.
// The follow is a record of the person's own (`MetricSubscription`); the one press makes one follow (a key per open dialog),
// and the server's refusals (you follow it already, the most there are) are shown as they are.

import { useQuery, useQueryClient } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";
import { Link } from "react-router";
import { api, docPath, errorMessage, isolate, newKey, t } from "@ferrum/client";
import { Alert, Button, Dialog, Field, toast } from "@ferrum/kit";

export type Kind = "Digest" | "Alert";

export interface FollowForm {
  kind: Kind;
  frequency: "Daily" | "Weekly" | "Monthly";
  condition: "Above" | "Below";
  limit: string;
  every: string;
}

export const FIRST: FollowForm = { kind: "Digest", frequency: "Weekly", condition: "Above", limit: "", every: "60" };

/** Why an alert's limit is not one yet: it is a number. */
export function limitProblem(form: FollowForm): string | null {
  return form.kind === "Alert" && !/^-?\d+(\.\d+)?$/.test(form.limit.trim()) ? t("The limit is a number.") : null;
}

/** Why an alert's minutes are not right: it checks every 15 to 1,440. */
export function everyProblem(form: FollowForm): string | null {
  const every = Number(form.every);
  return form.kind === "Alert" && (!Number.isInteger(every) || every < 15 || every > 1440) ? t("Check every 15 to 1,440 minutes.") : null;
}

/** Why `form` cannot be sent yet, or nothing. */
export function problem(form: FollowForm): string | null {
  return limitProblem(form) ?? everyProblem(form);
}

/** The record a follow of `metric` is, from the form: a digest has no limit, an alert no frequency. */
export function followBody(metric: string, form: FollowForm): Record<string, unknown> {
  if (form.kind === "Digest") return { metric, kind: "Digest", frequency: form.frequency };
  return { metric, kind: "Alert", condition: form.condition, limit_value: form.limit.trim(), check_every_minutes: Number(form.every) };
}

export function FollowDialog({ metric, name, start, onClose }: { metric: string; name: string; start: Kind; onClose: () => void }) {
  const qc = useQueryClient();
  const [form, setForm] = useState<FollowForm>({ ...FIRST, kind: start });
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  // One open dialog, one key: a second press of the same try is the same follow.
  const [key] = useState(newKey);
  const set = (p: Partial<FollowForm>) => setForm((f) => ({ ...f, ...p }));
  const wrong = problem(form);
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (busy || wrong) return;
    setBusy(true);
    try {
      await api.post(docPath("MetricSubscription"), followBody(metric, form), { idempotencyKey: key });
      toast(form.kind === "Alert" ? t("You will be told when {name} crosses {limit}", { name, limit: form.limit.trim() }) : t("You follow {name}", { name }));
      await qc.invalidateQueries({ queryKey: ["metrics", "follows"] });
      onClose();
    } catch (err) {
      setError(errorMessage(err));
      setBusy(false);
    }
  };
  return (
    <Dialog open onClose={onClose} title={form.kind === "Alert" ? t("Alert me about {name}", { name }) : t("Follow {name}", { name })}>
      <form className="stack" onSubmit={submit}>
        {error && <Alert tone="error">{isolate(error)}</Alert>}
        <Field label={t("Tell me")} htmlFor="follow-kind">
          <select id="follow-kind" className="select" value={form.kind} onChange={(e) => set({ kind: e.target.value as Kind })}>
            <option value="Digest">{t("Its value, as often as I ask")}</option>
            <option value="Alert">{t("When it crosses a limit")}</option>
          </select>
        </Field>
        {form.kind === "Digest" ? (
          <Field label={t("How often")} htmlFor="follow-frequency">
            <select id="follow-frequency" className="select" value={form.frequency} onChange={(e) => set({ frequency: e.target.value as FollowForm["frequency"] })}>
              <option value="Daily">{t("Daily")}</option>
              <option value="Weekly">{t("Weekly")}</option>
              <option value="Monthly">{t("Monthly")}</option>
            </select>
          </Field>
        ) : (
          <>
            <Field label={t("When it goes")} htmlFor="follow-condition">
              <select id="follow-condition" className="select" value={form.condition} onChange={(e) => set({ condition: e.target.value as FollowForm["condition"] })}>
                <option value="Above">{t("above")}</option>
                <option value="Below">{t("below")}</option>
              </select>
            </Field>
            <Field label={t("Limit")} htmlFor="follow-limit" required error={form.limit ? (limitProblem(form) ?? undefined) : undefined}>
              <input id="follow-limit" className="input" inputMode="decimal" value={form.limit} onChange={(e) => set({ limit: e.target.value })} />
            </Field>
            <Field label={t("Check every (minutes)")} htmlFor="follow-every" error={everyProblem(form) ?? undefined} hint={t("It is read for you as you, so it is your own figure.")}>
              <input id="follow-every" className="input" inputMode="numeric" value={form.every} onChange={(e) => set({ every: e.target.value })} />
            </Field>
          </>
        )}
        <div className="row" style={{ justifyContent: "flex-end" }}>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button type="submit" variant="primary" loading={busy} disabled={Boolean(wrong)}>
            {form.kind === "Alert" ? t("Set the alert") : t("Follow")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

/** What a follow of the person's own says in a line: what it watches, where it stands and why it is not delivered. */
export interface Follow {
  id: string;
  metric?: string | null;
  card?: string | null;
  kind?: string;
  condition?: string;
  limit_value?: string | null;
  state?: string | null;
  last_value?: string | null;
  last_error?: string | null;
  active?: boolean;
}

export function followLine(f: Follow): string {
  if (f.active === false) return f.last_error ? t("Stopped: {why}", { why: f.last_error }) : t("Stopped");
  if (f.kind !== "Alert") return f.last_error ? t("Not delivered: {why}", { why: f.last_error }) : t("Delivered as often as you ask");
  const watching = `${f.condition === "Below" ? t("below") : t("above")} ${f.limit_value ?? ""}`.trim();
  const where = f.state === "Crossed" ? t("crossed") : f.state === "Inside" ? t("inside") : t("not checked yet");
  return f.last_error ? t("{watching}: {where}; not read last time: {why}", { watching, where, why: f.last_error }) : `${watching}: ${where}`;
}

/** The person's own follows. */
export function MyFollows({ names }: { names: Map<string, string> }) {
  const q = useQuery({
    queryKey: ["metrics", "follows"],
    queryFn: () => api.get<{ rows: (Follow & Record<string, unknown>)[] }>(docPath("MetricSubscription"), { limit: 200, sort: "created_at desc" }).then((r) => r.rows),
  });
  if (q.isPending || q.isError || q.data.length === 0) return null;
  return (
    <section aria-label={t("Your follows")} className="flex flex-col gap-1">
      <h2 className="text-sm font-semibold">{t("Your follows")}</h2>
      <ul className="flex flex-col gap-1">
        {q.data.map((f) => (
          <li key={f.id} className="flex flex-wrap items-baseline justify-between gap-2 text-sm">
            <Link to={`/e/MetricSubscription/${f.id}`}>{isolate(f.metric ? (names.get(f.metric) ?? t("A metric")) : t("A number card"))}</Link>
            <span role="status" className="text-muted-foreground">{isolate(followLine(f))}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}
