# Reporting to hermes-beaver

hermes-beaver is the wall dashboard next to Hermes Agent. It shows what the agents are working on, who works on what (each agent's avatar), what is queued, what needs the owner and what finished. It only knows what it is told, and **scripts** tell it: Hermes's cron gate scripts, which already know what they hand to an agent and how it ended. The model never reports anything, so the dashboard costs no tokens: there is no MCP server and nothing about the dashboard in any prompt.

Every report is one `hermes-beaver call`. It writes to the store (`~/.local/state/hermes-beaver/events.db`), and the dashboard and the web view pick changes up within 10 seconds.

## `call`

```sh
hermes-beaver call <tool> '<json>'     # the JSON defaults to {}
hermes-beaver call <tool> -            # the JSON from stdin (for large ones, such as a sync snapshot)
hermes-beaver --store PATH call ...    # another store than the default
```

- On success it prints the result JSON on stdout.
- **Exit status:** `0` on success; `2` for invalid arguments, an unknown tool, or a request that doesn't fit the current state (e.g. finishing a task that is already finished); `1` for internal errors. The reason is printed on stderr.

## Rules

- **Never put secrets** (tokens, keys, webhook URLs, passwords) in titles, notes or summaries. They are shown on a wall display and on the LAN. The dashboard masks obvious ones, but don't rely on that.
- **Reporting must never break real work.** Use a short timeout (5 s), ignore every failure, and carry on.
- **Keep titles short:** one line saying what the task is. Titles are cut at 300 characters, notes at 500.
- **GitHub refs use the form `owner/repo#123`.**
- **Agents** are ids of 1-32 characters `a-z`, `0-9`, `-`, `_` (e.g. `susel`): what `[agents]` in the config is keyed by.

## `sync`: a gate's whole picture

A gate script that hands work to agents sends everything it knows in one call, whenever that changed: what runs now, what waits, and how recent runs ended. The dashboard makes its own view match. Repeating a snapshot changes nothing, and a lost one is made up for by the next, so the gate needs no bookkeeping beyond "did my picture change since I last sent it".

```json
{
  "origin": "flow",
  "running": [
    {"job": "3f2a9c1d", "agent": "susel", "ref": "owner/repo#12", "title": "Fix the parser",
     "url": "https://github.com/owner/repo/issues/12", "kind": "work", "started_at": 1796300000, "note": "attempt 2"}
  ],
  "queue": [
    {"job": "8b1e0f44", "agent": "adam", "ref": "owner/repo#14", "title": "Docs for the parser",
     "mode": "work", "note": "after owner/repo#12"}
  ],
  "finished": [
    {"job": "77c0d2e9", "outcome": "done", "summary": "PR #13 is up", "finished_at": 1796299000,
     "agent": "zygfryd", "ref": "owner/repo#11", "title": "Review the parser fix", "kind": "work", "started_at": 1796298000}
  ],
  "open": ["owner/repo#11", "owner/repo#12", "owner/repo#14"]
}
```

| Field | Meaning |
|---|---|
| `origin` | Required. The reporter, e.g. `flow` or `alice`. A sync only touches its own origin's tasks and queue. |
| `running[]` | What runs now. `job` (the reporter's id for the run) and `title` are required; `agent`, `ref`, `url`, `kind`, `note`, `started_at` (Unix seconds), `source` (`github` by default) are optional. |
| `queue[]` | What waits, in order. `title` is required; `agent`, `ref`, `url`, `mode`, `note` (why it waits) and `job` are optional. |
| `finished[]` | How runs ended. `job` and `outcome` (`done`, `failed` or `skipped`) are required; `summary` and `finished_at` optional. With `title` (and optionally the other fields of a running entry), a run the dashboard never saw running is recorded once, without waking the screen. |
| `open` | Optional. The refs the reporter still works on or waits for. Its other refs leave "Needs you" (as with `task_closed`). |

What the dashboard does with it, in one transaction:

- A running `job` without an open task of this origin starts one. One with an open task updates its title, agent, ref, url, kind and note when they changed.
- An open task of this origin whose `job` is no longer running is finished: with the outcome from `finished` when it's there, otherwise as `failed`, "ended without a result" (plus the queue entry's note when the same `job` waits in the queue again, e.g. "retry after 14:32 UTC").
- A `job` that runs again after it finished (a retry under the same id) starts a new task.
- The origin's queue is replaced by `queue` (an event only when it changed). Other origins' queues and `queue_set`'s stay as they are.
- Each list holds at most 500 entries.

Result: `{"started": 1, "updated": 0, "finished": 1, "imported": 0, "closed": 0, "queue_changed": true, "queued": 1}`.

## Simpler tools

For a script that reports one event at a time. Tasks started this way have no origin, and `sync` never touches them.

| Tool | Arguments | Does |
|---|---|---|
| `task_start` | `source` (`github`, `telegram`, `direct`) and `title`; optional `kind`, `ref`, `url`, `agent`, `cron_job_id` | Starts a task, returns `{"id": N, "existing": false}`. A `ref` with an unfinished task returns that one (`"existing": true`) and leaves the queue. |
| `task_update` | `id` or `ref`; `status` (`working`, `waiting_feedback`); optional `note` | `waiting_feedback` puts the task at the top of "Needs you" with the note as the question. |
| `task_finish` | `id` or `ref`; `outcome` (`done`, `failed`, `skipped`); optional `summary`, `pr_url` | A `done` GitHub task with a `pr_url` stays in "Needs you" as **ready for review** until `task_closed`; `skipped` and `failed` ones stay until a later task for the ref succeeds or it's closed. |
| `queue_set` | `items`: `[{title, ref?, mode?, url?, agent?, note?}]` | Replaces the queue of plain (origin-less) items with a full snapshot. |
| `task_closed` | `ref` | The issue or PR was closed or merged: it leaves "Needs you" and the queue. |
| `display_off`, `display_on`, `display_vacation` | `display_off`: optional `until` (RFC 3339) | The monitor's standby, when `[display] enabled` is on (README, Monitor). |

`cron_job_id` lets the kiosk close a task whose Hermes cron run ended without a report, from Hermes's cron ledger.

## Agents and avatars

Name the agents in the config; the dashboard shows the avatar (or, without one, the initial on a coloured disc) in place of the source badge, and the name in the row:

```toml
[agents.susel]
name = "Suseł"
avatar = "~/.config/hermes-beaver/avatars/susel.png"
```

Avatars are PNG, JPEG or WebP files of at most 2 MB, read when the dashboard and the web view start (restart them after changing one). Small square images with transparent corners look best: they are drawn at about 50 px, clipped round. The web view serves them at `/avatar/ID`, behind its token like every other route.

## Connecting Hermes

Nothing is registered in Hermes and no prompt mentions the dashboard. The gate scripts report:

- The IDCT flow's gate (`~/.hermes/scripts/idct_flow.py`, the slots of Suseł, Zygfryd and Adam): `save_state()` sends `sync` with origin `flow` whenever the picture changed, and the same picture again after 10 minutes. The queue carries why a job waits (retry, a paused agent, the repo's current item). An agent's `done` ends its run on the dashboard at once, because the helper saves the state.
- Alice's release gate (`alice-release-scan.py`, profile alice): origin `alice`, the same way.

A Python helper for such a gate:

```python
import json, os, subprocess

BEAVER = os.path.expanduser("~/.local/bin/hermes-beaver")

def beaver_sync(payload):
    """Send the dashboard this gate's picture. Never raises: reporting must not break real work."""
    if not os.path.isfile(BEAVER):
        return False
    try:
        r = subprocess.run([BEAVER, "call", "sync", "-"], input=json.dumps(payload),
                           capture_output=True, text=True, timeout=5, check=False)
        return r.returncode == 0
    except Exception:
        return False
```

## Checking it works

```sh
hermes-beaver call sync '{"origin": "test", "queue": [{"title": "hello", "agent": "susel"}]}'
hermes-beaver call sync '{"origin": "test"}'     # and gone again
```
