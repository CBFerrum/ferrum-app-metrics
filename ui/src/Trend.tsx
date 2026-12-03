// A metric's values period by period, read for the viewer (`/series`), drawn as a line; the current period, which is not
// over, is marked and dashed, and a metric whose series cannot be read says why.

import { useQuery } from "@tanstack/react-query";
import { api, isolate, t } from "@ferrum/client";
import { Dialog, Spinner } from "@ferrum/kit";

export interface Point {
  start: string;
  value: string | null;
  partial: boolean;
}

/** The points as a line over a `width` by `height` box: x by position, y by value, a missing value leaves a gap. */
export function line(points: Point[], width: number, height: number): { x: number; y: number; point: Point }[] {
  const nums = points.map((p) => (p.value === null ? null : Number(p.value)));
  const known = nums.filter((n): n is number => n !== null && Number.isFinite(n));
  if (known.length === 0) return [];
  const [lo, hi] = [Math.min(...known), Math.max(...known)];
  const span = hi - lo || 1;
  return points.flatMap((point, i) => {
    const n = nums[i];
    if (n === null || !Number.isFinite(n)) return [];
    return [{ x: points.length === 1 ? width / 2 : (i * width) / (points.length - 1), y: height - ((n - lo) * height) / span, point }];
  });
}

export function Trend({ name, format, onClose }: { name: string; format: (value: string | null) => string; onClose: () => void }) {
  const q = useQuery({
    queryKey: ["metrics", "series", name],
    queryFn: () => api.get<{ points: Point[] }>("/api/app/metrics/series", { metric: name, bucket: "month", periods: 12 }),
    retry: false,
  });
  const [w, h] = [320, 80];
  const pts = q.data ? line(q.data.points, w, h) : [];
  const done = pts.filter((p) => !p.point.partial);
  const now = pts.filter((p, i) => p.point.partial || i === done.length - 1);
  const path = (list: typeof pts) => list.map((p, i) => `${i ? "L" : "M"}${p.x.toFixed(1)} ${p.y.toFixed(1)}`).join(" ");
  return (
    <Dialog open onClose={onClose} title={t("{name} by month", { name })}>
      {q.isPending && <Spinner label={t("Loading…")} />}
      {q.isError && <p role="alert">{isolate(q.error instanceof Error ? q.error.message : String(q.error))}</p>}
      {q.data && pts.length === 0 && <p>{t("It has no values in these months.")}</p>}
      {q.data && pts.length > 0 && (
        <figure>
          <svg role="img" aria-label={t("{name} by month, the last {n}", { name, n: q.data.points.length })} viewBox={`-4 -4 ${w + 8} ${h + 8}`} width="100%">
            <path d={path(done)} fill="none" stroke="currentColor" strokeWidth="2" />
            {now.length > 1 && <path d={path(now)} fill="none" stroke="currentColor" strokeWidth="2" strokeDasharray="4 3" />}
            {pts.map((p) => (
              <circle key={p.point.start} cx={p.x} cy={p.y} r="2.5" fill="currentColor" />
            ))}
          </svg>
          <figcaption className="text-xs text-muted-foreground">
            {t("The last month is not over: its value is so far.")} {isolate(format(pts[pts.length - 1].point.value))}
          </figcaption>
        </figure>
      )}
    </Dialog>
  );
}
