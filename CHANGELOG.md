# Changelog

## 0.14.0

Package `metrics` 0.2.2 (still 0.2.x: what Intelligence declares). Needs the same platform as 0.13.0 (Studio's capability tiles and its public `builder::drill_down`). Database: one new field, `Metric.dimensions`; no package SQL.

- **A metric on a dashboard.** `add_to_dashboard` (`dashboard`, `view`: number or series) on a certified metric puts it on one of the caller's own Studio dashboards as a capability tile, saved as the caller: a dashboard they may not change refuses, one an app ships refuses (copy it, then add to the copy), a full one (100 items) refuses, and adding the same metric and view twice changes nothing. Each viewer of the tile reads the metric with their own rights. The certified metrics page has **Add to a dashboard** on each metric.
- **A metric's value says which records it counts.** `metrics.metric.value` (and `/value`) answers `drill_down`: the record and the list's own filters of a metric defined by one query; none for a composed or external one. The page has **See the records**, the list read with the viewer's rights.
- **A metric by a dimension.** A metric defined by one query in one currency declares up to 10 `dimensions`, certified with its definition (changing them makes it a draft; a metric without them keeps its hash). `metrics.metric.breakdown` (`by`, `top` 1 to 50, `order`) gives its value for each value of one of them, the rest as one figure, a linked record by its title, with the caller's own rights; an undeclared field is refused naming the declared ones, as is a composed, external or converted metric, and a dimension with more values than Studio reads at once.
- **Fifty follows means fifty.** Two follows saved at once by one person at 49 no longer both pass the count: the second waits for the first, then is refused.

## 0.13.0

Package `metrics` 0.2.1 (it now depends on `studio`, as the platform ships it in every workspace). Needs the same platform as 0.12.0. Database: package SQL `002_metrics.sql` replaces the unique index of one active follow per person and metric by one per person, subject, kind, condition and limit, and adds the index alerts are found by; new fields on follows, a new entity.

- **Follow a number card, or set an alert.** A follow is of a certified metric or of a Studio number card the person may open, as a digest (as before) or an alert: above or below a limit, checked every 15 to 1,440 minutes. The figure is read as the follower outside any write transaction; a crossing is told once however many runners check (the alert is claimed `for update skip locked` where it was last checked when the runner began); staying across tells nothing more, coming back inside or changing the limit re-arms it; a failed read keeps the state and says why; a person, metric or card that can no longer be read stops the alert, saying why. At most 50 active follows per person. New notification kind `metrics.alert`.
- **The Wren import is a record and an operation.** `POST import/wren` is gone: a Metric Import holds the model and its mapping and reviews it as it is saved; its action `accept` reviews it again against the metrics as they are then and brings the accepted measures in as drafts with the importer's own rights, all or none. Roles: Metric Author and Data Steward make their own.
- **External reads that hold the gate's connection are bounded.** A query operation, a save or an action runs in a transaction, and an external metric asks the engine over the network inside it. A workspace may now have four such reads under way at once; one more is refused, saying to try again, instead of holding another connection. Reads that hold none (digests, alerts, the endpoints) wait their turn.
- **Datasets in S3-compatible object storage (engine).** A dataset's path may be `s3://<store>/<prefix>`: a prefix of a store the operator lists in the engine's configuration, read only, with its keys in mounted files (never in the configuration, an answer, an error or the log). Read through the same reader's rows and hidden columns as files on disk. The engine image needs rebuilding and publishing for it (the lead's); the server is unchanged.
- Tests that a metric or dataset over a field its reader cannot read gives that reader no value, and that the data policy reaches metrics.

## 0.12.0

Package `metrics` 0.2.0 (its capabilities' version). Needs the same platform as 0.11.0. No database or interface change.

- **A metric's value, series and impact are operations.** `metrics.metric.value`, `metrics.metric.series` (`bucket`,
  `periods`) and `metrics.metric.impact` are queries of the gate: people's screens, Studio's capability tiles,
  processes, other apps through `uses`, and agents over MCP read a metric the same way, with the caller's own rights,
  writing nothing (before, only `/value`, `/series` and `/impact` gave them, and an agent's one way in was `snapshot`,
  which keeps a value). The endpoints answer from the same functions; a draft is its owner's, a deprecated one names
  its replacement, as there.

## 0.11.2

Package only. Needs the same platform as 0.11.0. No database or interface change.

- **Every action says what it promises.** Certify, deprecate and record a value (on metrics and datasets) carry a
  contract: their effect, what they return and what "done" means, as people's screens, processes and agents over MCP
  read them; deprecate's parameter is described.

## 0.11.1

Server and database. Needs the same platform as 0.11.0. A package SQL file (`sql/001_metrics.sql`) stops duplicate active
follows, keeping the first, then adds a unique index. No interface change.

- **Reading through Metrics' endpoints needs a Metrics role.** `/value`, `/series`, `/impact` and `/dataset` looked a
  metric or dataset up as the system and answered anyone signed in, with its description and lineage. They now refuse
  a person with no role reading Metric (or Dataset), and a certified one outside the reader's own rules is not found.
- **Impact names only what the caller may read.** A draft composed of a metric was named to every reader.
- **A digest is delivered once.** Two upkeep runners that read a subscription due both delivered it. The runner that
  writes now locks the subscription and finds it as it read it, or writes nothing.
- **The value is read with no transaction open.** An external metric's value (the engine, over HTTP) was read inside
  the delivery's transaction; it is read first, then written.
- **One active follow per person and metric**, by a unique index as well as the save's own check.
- **A round stops in time.** Upkeep stops starting deliveries after 240 seconds and leaves the rest to the next run,
  within the platform's 270.

## 0.11.0

No database or interface change. Needs Ferrum 0.4.0 (apps' upkeep runs one workspace at a time, on whichever replica is free).

- **Upkeep is one workspace's.** `maintenance(k, tenant)` delivers that workspace's followed metrics; the platform
  calls it per workspace where Metrics is installed, so Metrics no longer lists workspaces or checks for itself.

## 0.10.2

Server only. Needs the same platform as 0.10.1. No database change, no interface change.

- **A series ends on the workspace's day.** A metric's series took its current period and its last day from the UTC
  day: east or west of UTC, for part of every day, the period marked current was yesterday's or tomorrow's (at a
  month's or year's turn, the wrong month or fiscal year), and the workspace's today could fall outside it. It reads
  the workspace's today now.

## 0.10.1

Needs the same platform as 0.10.0. No database change. Interface only, `ui/dist` rebuilt with Ferrum-Frontend `06bd1a2`.

- The two routes to the screens apps no longer have (`apps/:app/settings`, `x/:app/:page`) are gone.
- The page starts through the frontend's `mountApp`, which keeps lists fresh for 30 seconds (Metrics said 5); the
  interface lint has no baseline file any more.

## 0.10.0

No database or interface change. Needs the platform's companion calls, as 0.9.0.

**The vault is the engine token's one home.** Metrics no longer reads `FERRUM_METRICS_ENGINE_TOKEN`: the token is the
installation's secret `engine.token` in Metrics' own vault, made by the first render of the service `metrics-engine`, or
kept where an operator set it (`PUT /api/operator/secrets/metrics/engine.token`) before one, and put on each request by
the vault for the hosts its rule names. The environment's token no longer wins, and the upkeep no longer copies it into
the vault. `metrics.engine_url` no longer names that variable as the secret it is given (`sends:`), so its stored value
applies whatever the environment holds. With no token in the vault, an external metric is refused with "Metrics' engine
for external sources is not set up on this server: Metrics' vault holds no engine.token (the service metrics-engine
makes it at its first render)".

**The engine reads only `FERRUM_METRICS_ENGINE_TOKEN_FILE`**, the file the service renders, and does not start without
it. CI runs its image on such a file.

## 0.9.0

Needs the platform's companion calls (Ferrum `9a9bd8f0` or later; its app API still says 0.3.9). No database or
interface change.

**The engine takes its token from the vault as it starts.** Metrics declares the service `metrics-engine` (Ferrum
docs/app-contract.md, *Declaring a service*): `ferrum task render service:metrics-engine to:<dir>` writes `token`, each
version the vault keeps on a line of its own, the current first. The first render makes `engine.token` where the vault
holds none (once, however many render at once), bound to the host of `metrics.engine_url`; where Metrics 0.8 copied it
from the environment it is kept as it is. `ferrum task vault_rotate level:service service:metrics-engine` rotates it:
Metrics sends the token before while the overlap of a day lasts, so restart the engine's pods within it.

**The engine reads `FERRUM_METRICS_ENGINE_TOKEN_FILE`** where set, taking any of its lines (each compared whole, in time
that does not depend on where it differs), and `FERRUM_METRICS_ENGINE_TOKEN` otherwise.

**The environment's token is copied into the vault only where it holds none**, under the secret's own lock
(`Vault::adopt`), so a render making it at the same moment is never overwritten.

## 0.8.0

Needs platform 0.3.9 (Ferrum `22d082f7` or later), which reads apps' operator settings. No database or interface change.

**The engine's address is a setting.** Metrics declares `metrics.engine_url` (`FERRUM_METRICS_ENGINE_URL`), kept in the
server's settings table and read at each use, so a change applies on every replica within seconds. The variable, when
set, still wins through this release.

**The engine's token lives in Metrics' own vault**, as the installation's secret `engine.token`: never revealed, put on
each request to the engine by the vault, and only for the hosts its rule names. `FERRUM_METRICS_ENGINE_TOKEN`, while it
is set, still wins and is kept in the vault once (under a database lock, so replicas starting together keep it once),
bound to the host of the engine's address at that moment. With neither, an external metric is refused with "Metrics'
engine for external sources is not set up on this server: its token is in neither FERRUM_METRICS_ENGINE_TOKEN nor
Metrics' vault (engine.token)". An address moved to a host the token's rule does not name is refused, saying so: change
the secret's rule with the address (`PUT /api/operator/secrets/metrics/engine.token/rule`). Before, the token went to
whatever address was set.

**Metrics takes a vault handle** in its registration (`HookRegistry::app("metrics", …)`), as the server registers it.

## 0.7.4

Rebuilt with Ferrum-Frontend 9e7190c, the design system as tuned after the landed build was reviewed. The left menu's icons are chosen so that none repeats on more than three rows and each fits its row; their drawings load beside the first page instead of inside it, so the page starts lighter; a row that scrolls sideways fades at the edge where there is more, in every browser and with reduced motion; a printed record leaves out empty fields and keeps its totals with the table; menus and popovers sit inside the page's landmarks for assistive technology; a selection bar folds what does not fit into More on a narrow screen. Nothing else changes.

## 0.7.3

The interface follows the upgraded design system, rebuilt with Ferrum-Frontend 76c4fad. Text uses the kit's type roles (nothing under 12px) and controls its height tokens; loading shows skeletons shaped like what is coming; empty, no matches, denied, offline and failed are told apart; status colours come from stored state ids. The interface check now runs the UI lint against an empty baseline. The home is rebuilt on the kit's work-home pattern: one page title, the main action as a button, queues with their counts, status at its natural width; its other own pages follow the same anatomy.

## 0.7.2

- **A value in a dataset that did not parse sent its whole raw row to the reader**, including other people's
  rows and hidden columns, because the file is parsed before a reader's rules apply. Such errors are no longer
  sent: a dataset that cannot be read, whether missing, unreadable or malformed, is refused as unavailable
  (503), and why goes to the engine's standard error for its operator (FLC-SEM-005).
- A reader is not told where things are either: Metrics' errors leave out the engine's address, and the
  engine's leave out a dataset's file paths. The server logs Metrics' detail as a warning.
- The KPI page says why a metric has no value without repeating its name.
- Found by walking the KPI page with the engine stopped.

## 0.7.1

- The KPI page says when a value was read from data older than its source allows, naming those sources, and
  says when a metric has no value now, with the reason, instead of seeming to load (FLC-SEM-007).
- Metrics' engine holds a query to terms nested at most 100 deep and 32 models read, a model's calculated
  columns and relationships to the same depth, and a semantic model to 32 models (it held 200), before
  anything is planned (FLC-SEM-006). A query of 3,329
  terms had taken over a minute to plan in a debug build, and planning cannot be stopped midway.
- A query's time is kept whether or not its work stops to yield: each runs as a task of its own, and the caller
  is refused once its wait and its time are up (a test on GitHub's faster runner had shown the time kept only
  when the work yielded). The task keeps its turn until it has stopped; one that panics is refused.
- Its threads have 64 MiB stacks, and DataFusion's recursion grows its stack as it needs
  (`recursive_protection`): a deep query can no longer overflow a thread and take the engine down.
- CI builds the engine's image, runs it read-only and unprivileged, asks it as Metrics does and stops it with
  SIGTERM; from main it publishes it as `ghcr.io/cbferrum/ferrum-metrics-engine` (`latest`, `sha-<commit>`).

## 0.7.0

Metrics read from external datasets (Ferrum's Logic Platform: FLC-SEM-005, -006, -007, -010).

- **Metrics' engine** (`engine/`, the binary `ferrum-metrics-engine`): a service of its own beside the server that plans a metric's query through its Wren semantic model with Wren's own engine (`wren-semantic-core` 0.5.1, pinned) and runs it on DataFusion 55 over the operator's CSV and Parquet datasets. One SELECT over the model's models runs; definitions, changes, statements, datasets named directly, files and URLs are refused, as is what Wren cannot plan exactly. Time, memory (nothing spills), rows and concurrency are bounded; a dataset belongs to one workspace; Metrics holds its token. See docs/engine.md and engine/Dockerfile.
- **External metrics** (`external`: a model and its query) and **External Sources**, described by Data Stewards: the rows each reader sees (by address, or by the values their roles map to), the columns only some roles see, and how fresh the data must be. The engine reads each dataset through a table that applies those in its own scan, for the one reader asking. An external metric is checked when saved, on its author's own view, and fixed by certification.
- **Stale is said**: a value read from data older than its source allows carries it under `stale`, and so does anything composed of it. With the engine gone, there is no value, said so.
- The README's changelog has rows for 0.5.0 and 0.6.0 again, as the platform's app contract asks.

## 0.6.0

Currencies, fiscal periods, kept values' meaning and owners, and Wren models (Ferrum's Logic Platform:
FLC-SEM-001, -004, -008, -009, -010 and FLC-QUAL-005).

- A metric summing amounts in several currencies can read them in one (`convert_to`, `currency_field`,
  `rate_date_field`, `round_to`): each row at the rate valid on its day, the latest from that day or
  before, direct or else inverse as documents take it, products exact, each total rounded half to even.
  How it converts is certified with its definition. A missing rate is said, with the currency and the
  day, never left out of a total; more currency-days than one read holds are refused, never cut short.
- Series by fiscal quarter and fiscal year, from the workspace's fiscal start month.
- A kept value keeps what the metric meant then (`definition`). Kept values are their readers' alone:
  Metric Authors and Data Stewards no longer read everyone's, and the values feed gives a key the values
  its own person kept. This is a narrowing of access.
- `POST /api/app/metrics/import/wren` reviews a Wren model's measures against the metrics defined here
  and creates what a reviewer accepts as drafts; conflicting definitions stay as they are, and what has no
  exact meaning is refused with its reason.
- The new fields' names, and those 0.5.0 added, in Arabic and Hindi (translated by the model, to be reviewed
  by native speakers). Rebuilt with Ferrum-Frontend 6216629.

## 0.5.0

Composed metrics and series (Ferrum's Logic Platform, W6). A metric can be a formula over other metrics by name (`[Company terms] / [Company customers]`), worked out in exact decimals from each part's value for the person reading it, so two people read two numbers from one definition. A metric is never made of itself, even by way of others; a composed metric is certified after its parts; a part deprecated or uncertified leaves it without a value, said so, as does a division by zero, never a zero. `impact?metric=` lists what a change to a metric reaches. `series?metric=&bucket=month&periods=12` gives a metric period by period by its `series_by` date field (or period by period from its parts), the period not yet over marked partial. Values say when they were worked out (`as_of`).

## 0.4.5

Rebuilt with Ferrum-Frontend 43d7779: the names of its models, fields and manifest in Arabic and Hindi (68 each in ui/src/locales/names, which the platform serves to every page of the workspace, so a record's labels, the launcher and the bar read in the person's language), and the sentences its pages still showed in English (split around a link or a figure, built in code from a template or word by word) whole and translated (12 words each in ui/src/locales). Translated by the model, to be reviewed by native speakers.

## 0.4.4

The assistant knows what its records mean in its pages (contributes.shell.assistant): their states, what counts and where figures come from, with questions it suggests asking there.

## 0.4.3

Rebuilt with Ferrum-Frontend 389b2af: its own words carry built-in Arabic and Hindi (13 words each, ui/src/locales, translated by the model and to be reviewed by native speakers), fetched for the page's language only. The labels it keeps in objects, its dialogs, its page titles and the words it keeps in variables go through t() as well, and the names and sizes it shows as they are keep their order right to left. Its pages are drawn once their words are in, and its entry carries only the parts of the kit it uses.

## 0.4.2

Rebuilt with Ferrum-Frontend 1f5981d: an action's link, code or token shown once is kept in a dialog to copy, and on a page that reads right to left, English left untranslated keeps its own order. Its own words go through the kit's t() (14 places), so a workspace's own words for its language reach them, and Admin, Interface words lists them under it (dist/words.json).

## 0.4.1

Rebuilt with Ferrum-Frontend 8a1c2e7: a workspace's own words for its interface (Admin, Interface words) reach its pages as they load; an attachment field that holds a picture shows it; and a value another record already has is said so, where the form said the record had been changed by someone else.

## 0.4.0

A dataset may pivot, and compare (FERRUM-ECOSYSTEM-010). Its columns still stay the same whatever
its rows, so certification keeps them as before:
- **A pivot names its values** (`pivot.values`, which needs Ferrum with named pivot values): one
  column for each, in that order, whatever the records hold, the column of a value no record has
  kept; the totals count every value. A pivot whose columns come from its rows is still refused.
- **A comparison** adds each measure's previous period (the period before, or the year before)
  beside it, as a Studio query's does.

## 0.3.3

Rebuilt with Ferrum-Frontend 9d80f4f: right to left, its pages mirror as they read (icons that point along the line, margins and alignment by the line's start and end, arrow keys along it), and the records pages' words are in Arabic and Hindi.

## 0.3.2

Rebuilt with Ferrum-Frontend 204b713: a new record's box whose default is 1 shows ticked, as it is saved. An action's dialog says every refusal, the errors on what the action made (another record's rows) among them, and an action with parameters and a confirmation asks once. A metric's and a dataset's definition is built on its page with Studio's report builder (what it is about, its columns or groupings and measures across linked records, filters, the period and sort), the first rows it gives shown beside it, or written as JSON as before: its field says `widget: studio_query`, which needs Ferrum with field widgets.

## 0.3.1

Rebuilt with Ferrum-Frontend b39fffb: its pages show times on a person's own clock when they chose one on their Account page, while today and due dates stay on the workspace's day.

## 0.3.0

Governed datasets, and the warehouse feed (FERRUM-ECOSYSTEM-010).

- **Dataset:** a table defined once as a Studio query: record fields, or groupings and measures,
  with filters and sort, reaching linked records and child tables by `link.field`. A pivot or a
  comparison is refused, since a warehouse needs columns that stay the same whatever the rows.
  It is checked against the records and its author's rights when saved.
- **Governed as a metric is:** a Data Steward who does not own it certifies it, which keeps its
  columns ("name (Label): type"). A changed definition puts it back in draft. It is deprecated
  naming what replaces it. Metric Readers see certified datasets only.
- **Lineage across records:** a metric's or a dataset's lineage now names each linked record it
  reads and by which field, e.g. "Customer: payment_terms_days; CustomerGroup (by customer_group):
  group_name".
- **The warehouse feed:** `GET /api/app/metrics/dataset?name=&format=csv|ndjson` gives a certified
  dataset's rows to whoever asks (an API key's person, for a warehouse), with their own rights, up
  to 10,000 rows. `x-ferrum-dataset-hash` carries the definition's fingerprint, and
  `x-ferrum-truncated` says when rows were cut short. CSV quotes as RFC 4180 does, and turns a text
  a spreadsheet would run as a formula into plain text; JSON lines carry the values exactly.
  `GET /api/app/metrics/values?since=` gives certified metrics' kept values after a time, oldest
  first, without who read them; `x-ferrum-next-since` is where the next load starts.
- The home page lists certified datasets with their CSV and JSON lines addresses.

## 0.2.2

Rebuilt with Ferrum-Frontend d350579: its pages show times on the workspace's clock, naming the zone when it is not the browser's, a draft numbered on submit is headed as a draft, and a record of an app that is not installed says so.

## 0.2.1

Rebuilt with Ferrum-Frontend 20d08e5: a record page reads an empty number or check as the server does, so an action whose condition needs one shows, and a workspace's settings open as their one record.

## 0.2.0

Followed metrics (FERRUM-ECOSYSTEM-010: scheduled delivery).

- A person follows a certified metric (`MetricSubscription`), daily, weekly or monthly, for
  themselves only, once each. On its day in the workspace, upkeep reads it with their own rights,
  keeps the value as theirs (a Metric Value), and tells them by `metrics.digest`, in the app unless
  they chose otherwise. Each follower sees only their own subscriptions.
- A metric deprecated since is said so once, naming what replaces it, and stops. One back in draft
  keeps why it was not sent, and is delivered again once certified. A follower no longer active
  keeps why too.
- Personal-data requests now reach metrics' owners and certifiers, terms' owners, readers of
  values and followers.

## 0.1.3

Rebuilt with Ferrum-Frontend ae13c69: in a workflow state that names what may change, the other fields show read-only, and the fields the state needs show required.

## 0.1.2

Rebuilt with Ferrum-Frontend daeadda: after an action runs, a record page shows what the action said it did rather than only that it is done.

## 0.1.1

Rebuilt with Ferrum-Frontend 89b7cc7: a field's label names its control for assistive technology, and a record whose title is a link shows that record's title, not its id.

## 0.1.0

Governed metrics on Studio (FERRUM-ECOSYSTEM-010).

- A metric as a Studio query of one measure, checked when saved; its lineage worked out from it.
- Certification by a Data Steward who does not own it; a changed definition back to draft.
- Values read with each person's own rights, at `/api/app/metrics/value`.
- Values kept as snapshots, with the definition's fingerprint.
- Deprecation naming the replacement; a glossary of business terms.
- Its own interface at `/kpis/`: the certified metrics by domain.
