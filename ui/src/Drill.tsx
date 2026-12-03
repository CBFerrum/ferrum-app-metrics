// The records a metric counts, as its value names them (`drill_down`): the list of its record with exactly its filters,
// read with the viewer's own rights, each row opening its record. A composed or external metric names none.

import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router";
import { api, docPath, isolate, t } from "@ferrum/client";
import { Button, Dialog, ListSkeleton, LoadFailed, StatePanel } from "@ferrum/kit";
import { useEntityMeta } from "@ferrum/records";

/** What a metric's value says it counts: an entity and the list API's own filters. */
export interface DrillDown {
  entity: string;
  filters: unknown[];
}

/** The button beside Follow and Trend, only for a metric that counts one list of records. */
export function DrillButton({ drill, onOpen }: { drill: DrillDown | null | undefined; onOpen: () => void }) {
  if (!drill) return null;
  return (
    <Button size="sm" onClick={onOpen}>
      {t("See the records")}
    </Button>
  );
}

const MOST = 50;

export function DrillDialog({ name, drill, onClose }: { name: string; drill: DrillDown; onClose: () => void }) {
  const meta = useEntityMeta(drill.entity);
  const rows = useQuery({
    queryKey: ["metrics", "drill", drill.entity, drill.filters],
    queryFn: () => api.get<{ rows: Record<string, unknown>[] }>(docPath(drill.entity), { filters: JSON.stringify(drill.filters), limit: MOST, titles: true }).then((r) => r.rows),
    retry: false,
  });
  const title = (r: Record<string, unknown>) => String((meta.data?.title_field && r[meta.data.title_field]) || r.id);
  return (
    <Dialog open onClose={onClose} title={t("What {name} counts", { name })}>
      <div className="stack" data-entity={drill.entity}>
        {rows.isPending ? (
          <ListSkeleton rows={5} />
        ) : rows.isError ? (
          <LoadFailed error={rows.error} onRetry={() => void rows.refetch()} />
        ) : rows.data.length === 0 ? (
          <StatePanel kind="empty" title={t("Nothing matches")} />
        ) : (
          <ul className="flex flex-col gap-1">
            {rows.data.map((r) => (
              <li key={String(r.id)}>
                <Link to={`/e/${drill.entity}/${String(r.id)}`}>{isolate(title(r))}</Link>
              </li>
            ))}
          </ul>
        )}
        {rows.data && rows.data.length >= MOST && <p className="text-xs text-muted-foreground">{t("Showing the first {shown}.", { shown: MOST })}</p>}
      </div>
    </Dialog>
  );
}
