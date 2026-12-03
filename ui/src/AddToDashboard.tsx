// "Add to a dashboard" on a certified metric: the person picks one of their dashboards and a number or a trend, and Metrics
// saves the tile as them (`add_to_dashboard`), so a dashboard they may not change refuses. Each viewer of the tile reads the
// metric with their own rights. One open dialog, one key: a second press of the same try adds nothing more.

import { useQuery } from "@tanstack/react-query";
import { type FormEvent, useState } from "react";
import { api, docPath, errorMessage, isolate, newKey, shell, t } from "@ferrum/client";
import { Alert, Button, Dialog, Field, toast } from "@ferrum/kit";
import { LinkInput } from "@ferrum/records";

export type View = "number" | "series";

/** Where a dashboard opens. */
export const dashboardPath = (id: string) => `/studio/dashboards/${id}`;

/** What the action posts. */
export function addBody(dashboard: string, view: View): Record<string, unknown> {
  return { dashboard, view };
}

/** `start`: a dashboard already chosen (opened from one). */
export function AddToDashboard({ metric, name, start = null, onClose }: { metric: string; name: string; start?: string | null; onClose: () => void }) {
  const [dashboard, setDashboard] = useState<string | null>(start);
  const [view, setView] = useState<View>("number");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [key] = useState(newKey);
  const any = useQuery({
    queryKey: ["metrics", "dashboards", "any"],
    queryFn: () => api.get<{ rows: unknown[] }>(docPath("Dashboard"), { fields: "id", limit: 1 }).then((r) => r.rows.length > 0),
    retry: false,
  });
  const submit = async (e: FormEvent) => {
    e.preventDefault();
    if (busy || !dashboard) return;
    setBusy(true);
    setError(null);
    try {
      const r = await api.post<{ added: boolean; dashboard: string }>(docPath("Metric", metric, "actions", "add_to_dashboard"), addBody(dashboard, view), { idempotencyKey: key });
      if (r.added) {
        const path = dashboardPath(r.dashboard);
        toast(t("Added to the dashboard"), "success", { action: { label: t("Open it"), onSelect: () => void (shell().navigate({ path }) || window.location.assign(path)) } });
      } else toast(t("It is already on that dashboard"), "info");
      onClose();
    } catch (err) {
      setError(errorMessage(err));
      setBusy(false);
    }
  };
  return (
    <Dialog open onClose={onClose} title={t("Add {name} to a dashboard", { name })}>
      <form className="stack" onSubmit={submit}>
        {error && <Alert tone="error">{isolate(error)}</Alert>}
        <Field label={t("Dashboard")} htmlFor="add-dashboard" required hint={any.data === false ? t("Make a dashboard in Studio first") : undefined}>
          <LinkInput id="add-dashboard" to="Dashboard" value={dashboard} onChange={(id) => setDashboard(id)} required />
        </Field>
        <Field label={t("Show it as")} htmlFor="add-view">
          <select id="add-view" className="select" value={view} onChange={(e) => setView(e.target.value as View)}>
            <option value="number">{t("A number")}</option>
            <option value="series">{t("A trend")}</option>
          </select>
        </Field>
        <div className="row" style={{ justifyContent: "flex-end" }}>
          <Button onClick={onClose}>{t("Cancel")}</Button>
          <Button type="submit" variant="primary" loading={busy} disabled={!dashboard}>
            {t("Add")}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
