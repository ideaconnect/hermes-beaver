# hermes-beaver: plan

A lightweight, full-screen dashboard that runs next to Hermes Agent and shows what it is doing.
It shows the current tasks and queue, what needs the owner's feedback, recently finished work,
system load, and an ASCII animal (`ui.animal`: beaver or ground squirrel) whose mood follows the agent's state.

v1 target: **bober-1**. Its address and other host-specific values live only in the gitignored
`secrets/` folder (template: `secrets.example/`). The app always runs
on the same machine as Hermes, and nothing in it is specific to this host, because the hardware may
be replaced.

---

## 1. Environment facts (checked 2026-11-03)

**bober-1**
- Ubuntu 26.04.1, kernel 7.0, glibc 2.43 (identical to the WSL build machine). 2 cores, 7.5 GB RAM, SSD `sda`.
- GPU: Intel JasperLake UHD, `i915` driver. `perf_event_paranoid = 4`.
- Monitor: Dell G3223Q on HDMI-1 (supports 4K; X runs it at 1920×1080@60). DDC/CI is supported, `/dev/i2c-*` is present, and `ddcutil` is not installed.
- Desktop: LightDM autologin → XFCE session for `bartosz` on `:0`. There is no `~/.config/autostart` yet.
- Installed already: `libegl1`, `libfontconfig1`, `libxkbcommon-x11-0`, DejaVu Sans Mono.

**Hermes Agent** (v0.22.5, `~/.hermes/hermes-agent`, runs as `bartosz`)
- One gateway process runs **both** Telegram turns and cron agent turns. One MCP server is therefore shared by all of them.
- MCP servers are configured under `mcp_servers:` in `~/.hermes/config.yaml`.
  - stdio is supported, and the gateway reconciles new servers within about 60 s, so no restart is needed.
  - The model sees tools as `mcp__<server>__<tool>`.
  - A failing tool returns an error to the model and never fails the turn.
  - Tool calls carry **no** session or job identity.
- If a server is **named** in a cron job's `enabled_toolsets`, that list becomes an allowlist, and the job's preflight blocks while the server is down. Servers that are not named are merged in automatically and never block. **So the server is never named in those lists.**
- `~/.hermes/SOUL.md` is loaded for Telegram and cron. Skill `SKILL.md` files are re-read on every cron run. An open Telegram session keeps its old system prompt until `/new`.
- Work sources (the cron job ids are in `secrets/host-notes.md`):
  - Bober slot 1 and slot 2: two cron jobs, `bober-issue-to-pr` and `bober-issue-to-pr-2`;
  - `github-pr-auto-review`: a cron job;
  - the Telegram DM.

- Bober's queue is computed in memory by its gate script on each 5-minute tick, and is not stored anywhere.
- Health sources. All are mode 0600 and owned by `bartosz`, so the dashboard must run as `bartosz`:
  - `~/.hermes/state/gateway.heartbeat` and `~/.hermes/gateway_state.json`
  - `~/.hermes/cron/executions.db`, table `executions(id, job_id, status, claimed_at, started_at, finished_at, error, …)`
  - `~/.hermes/cron/jobs.json` (`last_status`, `last_error`, …)
  - `~/.hermes/bober/state.json` (`consecutive_failures`)
- `~/.hermes/scripts` and `~/.hermes/skills` are **not** under version control.

---

## 2. Decisions

| Area | Decision |
|---|---|
| Stack | One Rust binary, `hermes-beaver`, with a Slint UI. OpenGL (`femtovg`) renderer by default; `SLINT_BACKEND=winit-software` is the fallback. |
| Display | Full screen at native 1920×1080 with large text, readable from a distance. Display-only: `Esc`/`q` quits, `F11` toggles full screen, the mouse cursor is hidden. |
| Screens | An app shell plus **one** pluggable screen in v1. How screens switch is decided when a second screen exists. |
| Layout | 2×2 grid with the left column at 60%. A header shows the hostname, the clock and a slot for the health banner. Lists that overflow end with "+N more". |
| Top-left | Running tasks, then the queue. Each shows source (GitHub, Telegram or Direct), title, ref `owner/repo#N`, and status with elapsed time. |
| Bottom-left | **Needs you** first, in this order: `waiting_feedback` → skipped → failed (including stalled) → PRs ready for review, oldest first. Below that, about 8 **recently finished** tasks with outcome and relative time. |
| Top-right | CPU, RAM, disk (busy % plus read/write MB/s) and GPU busy %. Each is a bar plus a 30-minute sparkline of 10 s window averages. |
| GPU | Vendor-neutral, read from DRM fdinfo (`/proc/<pid>/fdinfo`). No capabilities needed. The app's own PID is excluded. Root-owned clients such as Xorg are not visible (accepted). NVML is added only if NVIDIA hardware appears. |
| Bottom-right | ASCII animal with 4 states (**working / idle / needs-you / broken**) and "**N** tasks finished since \<go-live date\>". **No slot display.** |
| Task data | **Pushed**, not scraped. Two entry points share one code path that writes a SQLite store: MCP over stdio (`hermes-beaver mcp`, spawned by Hermes) for the model, and `hermes-beaver call <tool> '<json>'` for scripts. The GUI only reads the store, except for reconciliation, which writes through the same tool code path. |
| Who reports | The **Bober lifecycle is reported by code**: the gate tick sends the queue and task starts, `--mark` sends finishes, and closure detection sends closes. In Bober runs the model only reports `waiting_feedback`. For Telegram and Direct, the model reports start, update and finish, as instructed in SOUL.md. |
| What a task is | A GitHub task is one Bober job (`new`, `update` or `go`) or one pr-review run. A Telegram or Direct task is one request that needs real work (tool use). Gate-only ticks, `humor` and `bober-queue-notes` are excluded. |
| Health | Read **directly** (read-only) from Hermes files, because a broken agent cannot report its own failure. It drives a red banner and the *broken* beaver. |
| Reconciliation | A GitHub task still `working` after its cron execution ended is closed from that execution's status. A Telegram or Direct task with no update for 30 minutes shows as `stale?`. No Hermes plugin is used. |
| Counter | Counts tasks finished with outcome `done`, starting at go-live. It only increases. **No backfill.** |
| Masking | Every displayed title or note has URLs cut to the host (`hooks.example.com/…`) and long token-like strings replaced with `••••`. |
| Refresh | One 10 s tick. The clock ticks every second, seconds dimmed, so a frozen screen shows at once. Hermes files are re-read only when their mtime changes. |
| Brightness | Monitor backlight via **DDC/CI** (`ddcutil`): 20% when idle, 80% for 60 s on an event. Falls back to dimming the picture when DDC is unavailable: RandR gamma under X, a dark overlay since the move to Wayland (§14). |
| Wake events | A task queued, started or finished, a new feedback item, or a health state change. Metric updates never wake the screen. |
| Hermes changes | This repo **never writes into `~/.hermes`**. It ships `MCP.md` and `BOBER.md`; Bober applies the changes to its own scripts, skills, SOUL.md and config. |
| Deploy | Build on WSL. `make deploy` reads `secrets/deploy.env` (the whole `secrets/` folder is gitignored), copies files to the host, and runs an idempotent `install.sh`. |

---

## 3. Architecture

```
 Hermes gateway (Telegram + cron agents)
   │  stdio MCP: mcp__beaver__*
   ▼
 hermes-beaver mcp ───────┐
                          ├──► ~/.local/state/hermes-beaver/events.db  (SQLite, WAL)
 Bober gate scripts       │                       │
   └► hermes-beaver call ─┘                       │ read-only
                                                  ▼
 Hermes files (read-only) ─────────────►  hermes-beaver (GUI)  ◄──── /proc, /sys, fdinfo
   heartbeat, executions.db,                      │
   jobs.json, bober/state.json                    └──► ddcutil setvcp 10 (or a dim overlay)
```

**Subcommands**
- *(none)*: run the GUI.
- `mcp`: MCP stdio server.
- `call <tool> <json>`: run one tool. Exit 0 on success; non-zero plus a stderr message on failure.
- `demo`: GUI against a throwaway store filled with fake tasks, health states and synthetic load. Used for development under WSLg.

**Crate layout**
```
src/main.rs              CLI dispatch (clap)
src/config.rs            ~/.config/hermes-beaver/config.toml (+ defaults)
src/store/               schema + migrations, writer (used by tools), read queries for views
src/tools/               tool schemas + handlers (shared by mcp and call)
src/mcp.rs               rmcp stdio server exposing src/tools
src/metrics/             cpu.rs, mem.rs, disk.rs, gpu.rs (fdinfo), history.rs (ring buffer, 180 samples)
src/hermes/              read-only Hermes readers: heartbeat, executions, jobs, bober state
src/health.rs            health rules → HealthState
src/reconcile.rs         closes orphaned GitHub tasks from the execution ledger
src/brightness/          ddc.rs, dim.rs, controller.rs (wake timer, fade steps)
src/mask.rs              URL/token masking
src/ui/                  app shell, screens/main.slint, components (bar, sparkline, task row), art/<animal>/*.txt
src/demo.rs              fake data generator
deploy/                  install.sh, hermes-beaver.service, sway.conf, hermes-beaver-kiosk.{service,pam}
MCP.md, BOBER.md         hand-off docs for Bober
Makefile
secrets.example/         committed template for the gitignored secrets/ (deploy.env, config.toml)
```

**Key crates:** `slint` (features `renderer-femtovg` and `renderer-software`, backend `winit`), `rmcp` (stdio server), `rusqlite` (`bundled`), `serde`/`serde_json`, `clap`, `toml`, `time`.

**Config** (`~/.config/hermes-beaver/config.toml`; every key is optional):
```toml
[hermes]
home = "~/.hermes"
agent_jobs = []        # host-specific cron job ids; set in secrets/config.toml
heartbeat_max_age_secs = 180

[tasks]
stale_after_mins = 30
finished_rows = 8

[brightness]
method = "auto"        # auto | ddc | gamma | off
idle = 20
active = 80
active_secs = 60
exit_level = 80        # restored when the app exits

[metrics]
disk = "auto"          # block device behind /
```

---

## 4. Store and tools

**Tables**
- `tasks`: `id` (ULID), `source` (`github|telegram|direct`), `kind` (`new|update|go|review|chat`), `title`, `ref`, `url`, `pr_url`, `cron_job_id`, `status` (`queued|working|waiting_feedback|done|failed|skipped`), `note`, `summary`, `created_at`, `started_at`, `updated_at`, `finished_at`, `closed_at`, `reconciled` (bool).
- `queue_items`: `position`, `ref`, `mode`, `title`, `url`, `updated_at`. `queue_set` replaces the whole table atomically.
- `events`: `id`, `ts`, `kind`, `task_id`, `payload`. Append-only. Feeds wake events and the counter.
- `meta`: `go_live_at` (written on first open), `schema_version`.

**Tools** (identical over MCP and `call`; each tool's description says when to call it)

| Tool | Arguments | Effect |
|---|---|---|
| `task_start` | `source`, `title`, `kind?`, `ref?`, `url?`, `cron_job_id?` | Creates a `working` task and returns `id`. For GitHub, if an unfinished task with the same `ref` already exists, it returns that task (idempotent). |
| `task_update` | `id` **or** `ref`, `status` (`working`\|`waiting_feedback`), `note?` | `waiting_feedback` puts the task in "Needs you", with `note` as the question. |
| `task_finish` | `id` **or** `ref`, `outcome` (`done`\|`failed`\|`skipped`), `summary?`, `pr_url?` | Finishes the task. `done` increments the counter. |
| `queue_set` | `items: [{ref, mode, title, url}]` | Full snapshot. An event is recorded only if the snapshot differs from the previous one. |
| `task_closed` | `ref` | Sets `closed_at` on that ref's tasks, which removes them from "ready for review" and the failed or skipped groups. |

A `ref` resolves to the most recent unfinished task with that ref. Writers use WAL with `busy_timeout = 5s`.

**Derived views**
- **Needs you**, in this order:
  1. tasks in `waiting_feedback`;
  2. the latest `skipped` per ref;
  3. the latest `failed` per ref, where not closed and not followed by a later `done`;
  4. the latest `done` per ref that has a `pr_url` and is not closed (PR ready for review), oldest first.
- **Finished**: the latest `done|failed|skipped` tasks.
- **Stale**: `working` and `updated_at` older than `stale_after_mins`. This is shown in the UI and not stored.
- **Counter**: `count(done)` and `go_live_at`.

**Reconciliation**
- Applies to a GitHub task that is `working`, has `cron_job_id`, and is older than a 2-minute grace period.
- Find the execution of that job with `started_at ≤ task.started_at ≤ finished_at`.
- If that execution has finished, finish the task with `completed→done` or `failed→failed`, set `reconciled = true`, and use the summary "closed from cron ledger".

**Health rules** (any match turns on the red banner and the broken animal):
1. The heartbeat is older than `heartbeat_max_age_secs`: "Hermes gateway not responding".
2. The last 2 executions of `agent_jobs` both have status `failed`: show the first line of `error`, masked.
3. Bober `consecutive_failures > 0`.

---

## 5. Metrics

- **CPU:** from `/proc/stat` (aggregate line): `1 − Δ(idle+iowait)/Δtotal` over the window.
- **RAM:** from `/proc/meminfo`: `1 − MemAvailable/MemTotal`.
- **Disk:** resolve the device behind `/` (`sda` today). In `/proc/diskstats`, busy % = `Δio_ticks / Δms`, and read/write MB/s = `Δsectors × 512 / Δt`.
- **GPU (fdinfo):**
  1. List `/proc/*/fd` entries that link to `/dev/dri/*`, then read only those fdinfo files.
  2. Deduplicate clients by `drm-client-id` and skip our own PID.
  3. Handle both formats:
     - nanosecond counters `drm-engine-<class>: N ns` (i915, amdgpu, most ARM): busy = Σ ΔN / (Δt × `drm-engine-capacity-<class>`, default 1);
     - cycle counters `drm-cycles-<class>` / `drm-total-cycles-<class>` (Intel `xe`): busy = Δcycles / Δtotal-cycles.
  4. The gauge shows the busiest engine class. If no DRM device exists, the gauge is hidden.
- **History:** an in-memory ring buffer of 180 samples per metric. It is lost on restart, which is acceptable.

---

## 6. Brightness

- **Startup detection:**
  - `method = auto`: run `ddcutil detect --brief`, cache the bus number, then read VCP `0x10`. On success use DDC; otherwise use dim.
  - The Dell's on-screen menu must have DDC/CI enabled. The detection message tells you if it isn't.
- **DDC:** `ddcutil --bus N --noverify setvcp 10 <level>`. It goes over the cable's I2C channel (`/dev/i2c-N`), independent of X or Wayland. The startup probe retries every 5 s for a minute, because a monitor may not answer right after boot or a mode set; stopping the dashboard cuts the wait short. Fade 20→80 in 3 steps over about 1 s. Each event causes about 2 writes, which protects the monitor's EEPROM.
- **Dim:** a black overlay drawn by the dashboard itself, with opacity `1 − level/100`. It needs nothing from the compositor. (Under X this was `xrandr --brightness`, and `gamma` still parses as its name.)
- **Controller:**
  - A new wake event sets the level to active and restarts the timer.
  - After `active_secs` with no new events, fade back to idle.
  - On exit (SIGTERM included), set `exit_level`.

---

## 7. Deployment

- **`secrets/`** is gitignored as a whole. `secrets.example/` is the committed template.
  - `secrets/deploy.env`:
    ```
    DEPLOY_HOST=root@<host address>
    DEPLOY_USER=<desktop user>
    ```
  - `secrets/config.toml`: the host's dashboard config, such as `agent_jobs`.
  - `secrets/host-notes.md`: private notes about the host.
- **`make deploy`:**
  1. `cargo build --release` on WSL. The OS and glibc match the target, so no cross toolchain is needed.
  2. `scp` the binary and `deploy/` to a temporary directory on the host.
  3. `ssh` and run `install.sh` as root.
- **`install.sh`** (idempotent; prints each action):
  1. `apt-get install --no-install-recommends` the missing ones of `ddcutil`, `sway` and `kbd` (for `chvt`). Without recommends, no Xwayland. Add `DEPLOY_USER` to the `i2c` group and reload the udev rules.
  2. Install the binary to `~DEPLOY_USER/.local/bin/hermes-beaver` with an atomic rename.
  3. Install `secrets/config.toml` as `~/.config/hermes-beaver/config.toml` if it exists. Otherwise write a default config, but only if none exists.
  4. Install `~/.config/systemd/user/hermes-beaver.service` (`Restart=always`, `RestartSec=5`), `deploy/sway.conf` as `~/.config/hermes-beaver/sway.conf`, and `secrets/sway.conf` as `~/.config/hermes-beaver/sway.d/host.conf`. Check the sway config with `sway --validate` on the headless backend, and stop if it fails.
  5. Install the kiosk session: `/etc/pam.d/hermes-beaver-kiosk` and `/etc/systemd/system/hermes-beaver-kiosk.service`, which is aliased as `display-manager.service`. Disable, stop and mask the display manager it replaces (LightDM), then enable the kiosk.
  6. Unset what the X session exported into the user manager (`DISPLAY`, `XAUTHORITY`, the XFCE `XDG_*` paths).
  7. Start the kiosk if it isn't running. Restart it if its files changed, which makes sway restart the dashboard. Otherwise restart just the dashboard.
  8. If a `hermes-beaver mcp` process is running, `pkill` it so Hermes respawns the new binary. **Schema migrations must therefore be backward compatible.**

---

## 8. Hand-off documents (for Bober)

- **`MCP.md`**: what Bober needs to use the server.
  - The `config.yaml` snippet:
    ```yaml
    mcp_servers:
      beaver:
        command: /home/bartosz/.local/bin/hermes-beaver
        args: [mcp]
    ```
  - A warning **never** to add it to a job's `enabled_toolsets`.
  - Tool reference with schemas and examples.
  - `call` CLI usage for scripts.
  - `id`/`ref` semantics.
  - The rule "never put secrets in titles or notes".
- **`BOBER.md`**: the exact changes Bober makes to itself.
  - **Gate scripts** (both slots):
    - `queue_set` with the full computed queue on every tick;
    - `task_start` on dispatch, with `ref`, `mode`, `title`, `url` and its own `cron_job_id`;
    - `task_closed` when an issue or PR is seen closed or merged.
  - **`--mark` handler:**
    - `done` and `updated` → `task_finish(done, pr_url)`;
    - `skipped` → `task_finish(skipped)`;
    - `failed` → `task_finish(failed)`;
    - a stalled update (2 or more attempts) → `task_finish(failed, "stalled")`.
  - **pr-review script:** the same lifecycle with `kind = review`.
  - **Skills:** in `bober-issue-to-pr` and `github-auto-pr-review`, call `task_update(ref, waiting_feedback, note)` when blocked on the owner.
  - **`SOUL.md`:** a "Dashboard reporting" section for Telegram and CLI. It covers when to call `task_start`, `task_update` and `task_finish`, and says not to call them from Bober cron runs (the scripts do that).
  - **Robustness:** every script call uses a 5 s timeout, and its failure is ignored. The dashboard must never break Bober.
  - **Reminder:** run `/new` in Telegram afterwards.

---

## 9. Phases

Each phase ends with something visible on the real screen.

**Phase 0: Spikes (de-risk)**
- A Slint full-screen window on bober-1 `:0` with femtovg and with software rendering. Record idle CPU and RSS for each.
- An fdinfo GPU reading under load (`glxgears` or a Godot demo), cross-checked against `intel_gpu_top` (install `intel-gpu-tools` temporarily).
- `ddcutil detect` and `setvcp 10` on the Dell. Measure how long one call takes.
- Confirm the Bober gate script runs inside the cron execution window (reconciliation depends on this), and measure the heartbeat's write cadence.

**Phase 1: Skeleton, metrics and deploy**
- Crate, CLI, config, metrics collectors with unit tests against fixture `/proc` files.
- Slint shell with header and 2×2 layout. The metrics block is real; the other blocks are placeholders.
- `demo` subcommand.
- `secrets.example/`, a `Makefile`, and a minimal `install.sh` (binary, unit, autostart).
- *Done when:* it runs under WSLg in demo mode, and `make deploy` brings it up full screen on bober-1, surviving a reboot.

**Phase 2: Store, tools, MCP and `call`**
- Schema and migrations, tool handlers with unit tests, `call` subcommand, `rmcp` stdio server.
- An MCP smoke test that runs `initialize` → `tools/list` → `tools/call` over stdio.
- *Done when:* `call` and MCP produce identical store rows, and the smoke test passes in CI (`cargo test`).

**Phase 3: Task panels and beaver**
- Top-left and bottom-left views from the store, the masking module (with tests), the stale rule, the counter and `go_live_at`.
- Four ASCII frames per animal, chosen by state. The beaver is original; the squirrel's working frame is the art from idct.tech, and its other moods change the eyes and the bulb.
- *Done when:* demo mode shows every list state, including overflow ("+N more"), empty lists, and each beaver state.

**Phase 4: Health and reconciliation**
- Hermes readers (read-only SQLite via `mode=ro` URI), health rules, banner, reconciliation, with fixture-based tests.
- *Done when:* on bober-1, today's credential failure (if still present) shows the banner and the broken beaver.

**Phase 5: Brightness**
- DDC and gamma backends, controller and wake events. `install.sh` gains `ddcutil` and the `i2c` group.
- *Done when:* the screen sits at 20%, a `call task_start …` raises it to 80% for 60 s, and with `method = gamma` the behaviour matches.

**Phase 6: Hand-off and go-live**
- Write `MCP.md` and `BOBER.md`. You give them to Bober.
- End-to-end check:
  - a Telegram request appears as a task and finishes;
  - the Bober queue appears within one tick;
  - a dispatched issue moves from queue → working → done → "ready for review";
  - closing the issue removes it;
  - the counter increases.
- *Done when:* the end-to-end check passes and the store records `go_live_at`.

---

## 10. Testing

- **Unit tests:** metric parsers (fixture files for `/proc/stat`, `meminfo`, `diskstats`, and i915/amdgpu/xe fdinfo samples), masking, tool handlers, derived views, health rules, reconciliation. They use an in-memory or temp SQLite and fixture Hermes files.
- **Integration test:** the MCP stdio smoke test.
- **UI:** checked manually in `demo` mode, under WSLg and on the target screen.
- **Footprint check before go-live:** idle CPU < 1% of one core, RSS within a few tens of MB.

---

## 11. Risks and limits

- **Hermes internals can change on `hermes update`:** the MCP config, `executions.db` schema and heartbeat location. The readers fail soft (the health banner says "cannot read X") instead of crashing.
- **The model may forget to report Telegram tasks.** The `stale?` rule makes this visible. Bober's lifecycle does not depend on the model.
- **fdinfo does not see root-owned GPU clients** (Xorg).
- **DDC/CI can be switched off in the monitor's on-screen menu.** The app then falls back to gamma.
- **The two writers (MCP child and `call`) share SQLite.** WAL with busy timeouts covers this. Tool calls stay small.

## 12. Out of scope for v1

Screen switching and additional screens; NVIDIA/NVML and other vendor-specific GPU code; history backfill; slot display;
collecting data from other machines; any interaction beyond quit and full-screen toggle.

---

## 13. Changes made during implementation

Spike results and implementation details that changed the plan above:

- **Renderer: software by default.** Spike #1 measured, full-screen at 1080p on the target, 2 minutes each:

  | Renderer | CPU | RSS |
  |---|---|---|
  | OpenGL | 0.025% | 95 MB |
  | Software | 0.025% | 23.5 MB |

  Brightness moved to DDC/CI, so no in-app animation needs the GPU. `[ui] renderer = "opengl"` or `SLINT_BACKEND` switches back.
- **GPU gauge: whole-GPU sysfs counters first, fdinfo as the fallback.** Spike #2 showed that fdinfo read as the desktop user misses the root-owned Xorg, which did 55–75% of the render work under load. The gauge would have read 22–55 points low.
  - The app now reads, without privileges: i915 `rc6_residency_ms`, xe `idle_residency_ms`, or amdgpu `gpu_busy_percent`.
  - fdinfo is used only when none of those exists.
  - Still no vendor-specific code paths beyond probing these files.
- **MCP server is hand-written** (line-delimited JSON-RPC: `initialize`, `ping`, `tools/list`, `tools/call`) instead of `rmcp`. This avoids a tokio runtime. Tested against Hermes's own Python MCP client (SDK 2.3.0, protocol 2025-11-25).
- **Task ids are integers**, not ULIDs.
- **DDC writes use `--skip-ddc-checks`** after a startup probe. Spike #3 measured about 60 ms per write instead of about 410 ms, with every read-back correct.
- **Reconciliation matches by `cron_job_id`.** Spike #4 confirmed every gate dispatch falls inside its own job's execution window. The two slots' windows overlap, so the job id is required. The ledger keeps about 19 hours.
- **"Needs you" groups 2–4 are GitHub-only.** Only refs have a close lifecycle. A failed Telegram task shows under "Recently finished".
- **The animal's needs-you sign ignores PRs waiting for review.** There are usually some, and the sign would never come down. The caption still counts them.

## 14. Added after v1

- **Monitor standby.** There's no point lighting an empty room.
  - **Tools:**
    - `display_off`, with an optional `until`;
    - `display_on`;
    - `display_vacation`.

    Like the other tools, they only write to the store: the request with its time, in `meta` keys `display`, `display_since` and `display_until`, plus an event.
  - **Daily schedule:** `[display] off_at` / `on_at` in the config.
  - **Who wins:** the latest of the owner's request and the last scheduled switch. A request holds until the next switch.
    - An `off` with `until` holds until that time, even across a switch on, then hands back to the schedule.
    - Vacation ignores the schedule until `display_on`.
  - **Replies:** every result says when the state next changes by itself, so Hermes can confirm "off until 09:00".
  - **`timezone`** in the config sets `TZ` at startup. The target runs on UTC while the owner is in Europe/Warsaw; this fixes the clock too, without touching the host's zone, which Hermes also uses.
  - **Switching** happens on the GUI's tick, through the compositor (originally X DPMS; see *Wayland kiosk* below):
    - Sway's IPC socket (`$SWAYSOCK`): `output * power off` puts the monitor into standby, and `output * power on` wakes it, as `swaymsg` would. The dashboard speaks the protocol itself ([`src/sway.rs`](src/sway.rs)).
    - Checked on the target: the HDMI connector's DPMS goes Off and On, and DDC/CI still answers in standby.
    - The monitor must stay on its input. A monitor that scans its inputs when the picture goes (the Dell's Auto Select) can keep cycling its HDMI hotplug signal after standby, about every 5 s, and never settle back: the screen flickers after waking. Turn input auto-selection off in the monitor's menu; `ddcutil setvcp 60 <input>` stops a running scan.
    - Every 60 s the dashboard reads back the outputs' power (`GET_OUTPUTS`) and switches again if it doesn't match: a switch that doesn't take hold is caught within a minute instead of the next day. It logs when such a drift starts and ends.
    - A new request applies its state again even when the wanted state stays the same (its `since` moved), so `display_on` fixes a dark screen at once instead of at the next read-back (issue #33).
    - Not `wlopm` (wlr-output-power-management), which it used until 2026-11-12. That protocol addresses a `wl_output`, and sway 1.12 can withdraw the `wl_output` of an output it powered off: `wlopm --on` then finds no output, exits 0, and the screen stays dark. On `susel` the screen stayed dark after the 09:00 switch, while the log said "monitor on", most likely from 2026-11-10 (DDC writes, which a monitor without signal refuses, failed from then on) and certainly on 2026-11-12. After four days of uptime even an immediate `--off` then `--on` reproduced it; on a fresh sway on 2026-11-07 it had worked. Sway's command addresses the output by name in its config, so it works in any state, including an output that was unplugged and came back while off.
    - A key press or pointer move wakes it without changing the request. After 600 s without input it goes back into standby; that was the X DPMS default timeout. The key that wakes the monitor does nothing else, so an Esc doesn't also quit.
    - With every output powered off, sway shows the window on no output: keys still reach it (it keeps the focus), the pointer doesn't. So the dashboard also listens to the compositor's idle notifications (`ext-idle-notify-v1`, [`src/idle.rs`](src/idle.rs)), which count any input on the seat, as swayidle relies on. A key arriving within a second of the wake those notifications reported still counts as the waking input and does nothing else.
  - **Brightness:** in standby, events don't trigger the brightness boost. Waking gives the usual active minute.
  - **Restarts:** a restart re-applies standby. Stopping the dashboard wakes the monitor.
  - **Off switch** (2026-11-19, issue #37): `[display] enabled = false` for a monitor that isn't the dashboard's any more, now that the web view and the desktop app show it elsewhere. The kiosk then never connects to sway for output power, so no schedule, request, input or read-back reaches the monitor. The display tools refuse (`Invalid`, exit 2) and store nothing, so switching it back on later starts from the requests made before, not from ones that never acted. The web view drops its screen line. Brightness keeps its own switch (`[brightness] method`). The times may stay in the config. Older binaries reject the key, so the binary has to land first.
  - **Hermes:**
    - quick commands `/sleep`, `/awake` and `/vacation` (zero tokens; `/wake` is a Hermes built-in) run `hermes-beaver display …`, which prints one line;
    - a SOUL.md rule covers natural-language requests.
- **Ticking seconds.** The clock shows dimmed seconds, so a glance tells whether the dashboard is alive (the 10 s refresh runs on the same thread). The seconds are scheduled just after each wall-clock second, so they never skip.
- **Patched Slint core.** In Slint 1.18.x the software renderer stopped repainting a Text that changes rarely after about 1024 updates to other text ([slint#14435](https://github.com/slint-ui/slint/issues/14435)): the clock froze while the rest of the screen kept updating. `vendor/i-slint-core` is 1.18.1 with the upstream fix ([slint#14543](https://github.com/slint-ui/slint/pull/14543)), wired in through `[patch.crates-io]`; see `vendor/README.md`.
- **Wayland kiosk** (2026-11-07, on `susel`: Ubuntu 26.10, 12 cores, AMD Phoenix iGPU on `amdgpu`). LightDM, Xorg and XFCE are replaced by sway 1.12 running only the dashboard.
  - **Compositor: sway.** It's GPU accelerated: wlroots' GLES2 renderer on radeonsi. Its config can turn Xwayland off (`xwayland disable`) and set the output mode (1920×1080@60), and it can power outputs off and on from IPC for standby. cage is smaller, but it can't do the first two from its config. The config ([`deploy/sway.conf`](deploy/sway.conf)) has no bar, no key bindings, no borders and no wallpaper (`swaybg_command -`). Ctrl+Alt+F*n* still switches to a text console.
  - **No X11 anywhere.** Xwayland isn't installed and is disabled in the config. The binary is built with Slint's `backend-winit-wayland` only. Standby goes through sway's IPC and dimming draws an overlay, so the app never runs `xset` or `xrandr`. The only X11 code left in the binary is arboard's clipboard, which nothing calls.
  - **Session:** a system unit runs sway as the desktop user on tty7, with a logind session through PAM (`pam_systemd`). That session gives sway the GPU and the input devices, but only while it is active, that is while tty7 is the VT in front. The console boots on tty1 and nothing else switches, so the unit runs `chvt 7` as root before sway, as a display manager would. Without it, sway times out after 10 s on every start ("Timeout waiting session to become active"). Before that the unit runs `udevadm settle`: at boot amdgpu replaces the firmware framebuffer (simpledrm) at about the time sway starts, and sway gives up on a card that doesn't open yet. `Restart=always`. No greeter or display manager is involved.
  - **Startup:** sway's `exec` imports `WAYLAND_DISPLAY` into the user manager and restarts `hermes-beaver.service`. Sway splits commands at `;` even after `exec`, so the steps are chained with `&&`. `sway --validate` doesn't see deferred commands.
  - **Fullscreen:** sway fullscreens the window with a rule on the app_id `hermes-beaver`. The app's own request loses a race: Slint follows sway's first configure, which comes before the window maps and isn't fullscreen yet, and withdraws the request.
  - **Measured on the target** (PSS): sway 95 MB, almost all of it the radeonsi driver; the dashboard 26 MB. Its RSS is about 38 MB, 16 MB of which are the two shared frame buffers that Xorg used to hold. The OpenGL renderer works on Wayland too, at about 108 MB RSS.
- **Web view** (2026-11-17). `hermes-beaver web` serves the dashboard as a read-only page for other computers and phones on the LAN. The kiosk stays native Slint; the web view is the one HTML exception.
  - **Its own process and user unit** ([`hermes-beaver-web.service`](deploy/hermes-beaver-web.service), `WantedBy=default.target`). Lingering starts it at boot without sway, so it keeps working while the kiosk is down, and a bug in it can't freeze the screen. It samples metrics on its own 10 s tick, so its sparklines start empty after a restart, as the kiosk's do.
  - **Never writes.** It opens the store read-only (`SQLITE_OPEN_READ_ONLY`, `query_only`) and doesn't reconcile. Reconciliation reads the open tasks outside its write transaction, so two reconcilers could both finish one task. While the kiosk is down, a cron task whose run ended still shows "working" until the kiosk is back (it restarts within 5 s).
  - **One set of display rules.** [`src/view.rs`](src/view.rs) builds plain rows: the kiosk copies them into Slint's types, the web view serialises them. [`src/feed.rs`](src/feed.rs) is the refresh both share: store, Hermes health, metrics and demo.
  - **Differences from the kiosk:** full lists instead of "+N more" (finished tasks still stop at `finished_rows`); the monitor's requested and scheduled state ("Screen in standby until 09:00"); links on a task's `pr_url`, else `url`, but only `https://github.com/` ones. Titles stay masked.
  - **Page:** [`web/index.html`](web/index.html), one file with inline CSS and JS and no framework, built into the binary. From 1200 px wide it uses the kiosk's grid, with "Needs you" and "Recently finished" as two panels on the left; narrower, one column with "Needs you" first. Dark theme only. It polls `/state.json` every 5 s. The host's clock ticks in the browser from the server's time and zone offset. "updated N s ago" turns amber after 30 s without an update and becomes "*name* not responding" after 2 minutes. The tab title shows the needs-you count and a `⚠` for the health banner. A section redraws only when its data changed, so a text selection survives the polls.
  - **`/state.json` is not an API.** Its shape follows the page; scripts use MCP or `call`. It carries the build (the version plus the binary's mtime), and an open page reloads itself once when that changes.
  - **Server:** `tiny_http` 0.12 without TLS, with three routes (`/`, `/state.json`, `/favicon.svg`). Synchronous, no async runtime. It answers only to an IP address or a LAN name (a single label, `.local`, `.lan`, `.home`, `.home.arpa`, `.internal`) and gives 403 to any other `Host`, which keeps pages on other sites from reading it through DNS rebinding. Responses send `Referrer-Policy: no-referrer` and the page a strict CSP.
  - **Not done:** no TLS, so it stays on the LAN (`[web] listen`, default `127.0.0.1:8788`), and no login (an optional token came later: *Token and desktop app* below). Access from outside would be a Caddy site with `basic_auth` in idct-edge, sending the upstream's address as `Host`. (Done on 2026-12-09, with the token as the only login: §16.)
  - **Measured on the target:** idle CPU 0.033% of one core, the same with one tab polling. 12 MB RSS (6.9 MB PSS), 8 threads.
- **Token and desktop app** (2026-11-18, issue #35). The web view in a window of its own for other computers, behind a token.
  - **Token:** `[web] token_file` names a file whose contents (trimmed, at least 16 printable ASCII characters) every request must carry: `Authorization: Bearer <token>` from the app, or HTTP Basic with any user name and the token as the password, so a browser's own sign-in prompt works too (a 401 sends `WWW-Authenticate: Basic`). The method and `Host` checks come first, so a rebinding page gets 403 and no prompt. Comparison doesn't stop at the first differing byte. The file is read at start; an unreadable or short one stops the web view instead of opening it. Without the key there's no token, as before. `install.sh` generates a missing token file (32 random bytes as hex, `root:<user>` 0640) and never touches an existing one or its directory.
  - **App: Tauri 2** on the system's web view (WebKitGTK, WebView2, WKWebView), not Electron: a 9 MB binary, a 3.2 MB `.deb`. It's `desktop/`, a crate with a `[workspace]` of its own, so the dashboard's dependencies, build and CI job stay as they were; CI has a second job for it.
  - **The window loads only `beaver://localhost/`** (`http://beaver.localhost/` on Windows), a custom protocol the app answers itself ([`desktop/src/gateway.rs`](desktop/src/gateway.rs)). `/__app/setup` is its own form; every other `GET` is fetched from the dashboard with the bearer token (`ureq`, no redirects followed) and passed on with its content type, cache and security headers. So the page is the browser's page, unchanged, its relative `state.json` poll goes through the same door, and the token never reaches the page. No Tauri commands or capabilities exist: Tauri counts user protocols as local, so the dashboard page would get any that did.
  - **Setup:** the form checks the address and token against `/state.json` (a 200 must be the web view's JSON) before saving; a refusal says why (refused token, unreachable, a non-LAN host name, another site). Settings live in the app's config dir (`settings.json`, 0600). A 401 later (the token was rotated) shows the form again: on a page load directly, on a poll by navigating the window there. An unreachable dashboard gets a page that retries every 10 s. WebKitGTK doesn't follow redirects from a custom protocol, so those pages move on with `<meta http-equiv="refresh">`.
  - **Keys:** an initialization script posts F11 (toggle) and Esc (leave) to `/__app/fullscreen`, which only answers `POST`, so a link or an image can't toggle it. Ctrl+, opens the form. The last state is saved and restored at start; `--fullscreen`, `--windowed` and `--setup` override.
  - **Links:** navigation outside the protocol and new-window requests are refused; `https://github.com/` ones go to the system's browser (`open`). The window title follows the page's (`(2) Beaver · susel`).
  - **Measured** in Xvfb with software GL (no GPU), full screen at 1920×1080 on the busy demo, 60 s idle: 9 MB binary; app 108 MB, WebKit's web process 244 MB and network process 30 MB PSS (373 MB together); CPU 0.3% and 1.9% of one core. With `WEBKIT_DISABLE_DMABUF_RENDERER=1` the web process drops to 97 MB (220 MB together). Not measured on a desktop with a GPU, where the buffers live elsewhere.
  - **Not done:** TLS (the address may be `https://` behind a proxy, which then needs to pass the `Authorization` header on; §16 does this through Caddy); keeping the token in the system's keyring instead of the 0600 file; signed or notarised installers.

## 15. Reported by the gates, with the agents' avatars (2026-12-03)

The dashboard was switched off on 2026-11-30 because it cost tokens: the `beaver` MCP server put its eight tool schemas into every model call, and SOUL.md and the skills told the model to report its own work. It came back the other way round.

- **No MCP server, no model reports.** `hermes-beaver mcp`, `src/mcp.rs`, MCP.md and BOBER.md are gone. Only scripts report, with `hermes-beaver call` ([REPORTING.md](REPORTING.md)): Hermes's cron gate scripts know what they hand to an agent and how it ended, so the list changes when a gate dispatches, requeues or closes a job, and no prompt mentions the dashboard.
- **`sync`.** A gate sends its whole picture (running jobs, the queue with why each waits, recent outcomes, the refs still open) whenever it changed. The dashboard matches its own tasks of that `origin` to the gate's `job` ids: new ones start, missing ones finish (with the gate's outcome, or "ended without a result"), a job that runs again starts a new task, the origin's queue is replaced. A repeated snapshot changes nothing and a lost one is made up for by the next, so a gate keeps no more state than "did my picture change". The IDCT flow's `idct_flow.py` sends it from `save_state()`, under its lock, so pictures arrive in order; Alice's release gate the same way.
- **Schema v2.** `tasks` gets `agent`, `origin` and `job`; `queue_items` is rebuilt keyed by `(origin, position)` with `agent` and `note`, so each reporter has a queue of its own (`queue_set`'s is origin `''`). Old columns stay, so an older binary still reads it.
- **Agents and avatars.** `[agents.ID]` names an agent and its avatar. The kiosk decodes the avatars once at start (Slint's own PNG/JPEG decoders; no new crates) and draws them round in place of the source badge; without one, the initial on a disc whose colour follows the id. The web view serves them from memory at `/avatar/ID` (PNG, JPEG or WebP, at most 2 MB). Reporter-managed tasks never show "stale?": the reporter keeps them current.
- **The monitor is left alone by default.** `[display] enabled` defaults to `false`: standby and wake through the compositor left the monitor dark too often. The schedule, the display tools and wake on input stay behind `enabled = true`.
- **1440p.** The layout stays drawn for 1920x1080 logical pixels; a 2560x1440 output runs with sway's `scale 1.333333` (and the client's fractional scaling), so everything keeps its place and gets sharper.

## 16. No kiosk, reached from outside the LAN, the desktop app on Fedora (2026-12-09)

The owner took the dashboard off susel's monitor (he may unplug it) and watches it from a Fedora laptop, at home or away.

- **`DEPLOY_KIOSK=no`.** `install.sh` then installs only the binary, the config, the avatars and the web view's unit: no sway, ddcutil or kbd packages, no `i2c` group, no dashboard unit, no sway config, no kiosk session. A kiosk installed before is stopped and disabled (`systemctl disable --now`, which also drops its `display-manager` alias) and the dashboard unit stopped; their files stay, so `DEPLOY_KIOSK=yes` brings them back. Nothing takes the display manager's place: the monitor shows the tty1 console. The default stays `yes`.
- **`user_install` made root-owned directories.** `install -D` creates missing parents as root, so `~/.config/hermes-beaver/` with its `avatars/` and `sway.d/` belonged to root after the first deploy, and the user couldn't write there (a backup of the config failed). `user_install` now creates the parent as the user first, and `install.sh` hands back the directories an older run left.
- **`make deploy-local`.** susel deploys to itself, and root has no SSH login there, so `make deploy` can't reach it. `deploy-local` stages the same files in a `mktemp -d` directory and runs `install.sh` through `sudo`.
- **From outside: the host's own Caddy.** susel already runs the edge for its other sites (the `caddy` container, Caddy with FrankenPHP, config in `~/services/caddy/conf/Caddyfile`), behind Cloudflare. A site block for `taskforce.idct.tech` proxies to the web view's LAN address, which the container reaches, with `header_up Host {upstream_hostport}`: the web view keeps its DNS-rebinding guard and sees the address it answers to. Caddy got the certificate over HTTP-01 through Cloudflare's proxy, as for the sibling subdomains.
  - **The token is the only login**, not Caddy's `basic_auth` as §14 planned: the desktop app sends one `Authorization` header, and a second login in front would need it to carry two credentials. The token is 256 random bits, and every route, the avatars included, gives 401 without it.
  - Cloudflare terminates TLS, so it sees the token and the page. Accepted, as for the other sites behind it.
  - **Caches.** The favicon and the avatars were `max-age`, which a shared cache may keep and hand to requests without the token (Cloudflare caches `.svg` by default). They're `private, max-age` now; the page and `/state.json` were `no-store` already. Checked through Cloudflare: `cf-cache-status: BYPASS`.
- **The app's default scheme.** An address typed without one used to get `http://`. For a public name, the first request then carried the token in plain text to the proxy, which answered with a 301 to HTTPS (and the app follows no redirect, so it failed too). Now an IP address or a LAN name, the names the web view answers to, gets `http://` and any other name `https://`. An explicit `http://` stays, for plain HTTP inside a VPN.
- **The Fedora RPM, built in a container** (`desktop/fedora/`, `make desktop-rpm`). Fedora 44 packages Rust 1.100 and WebKitGTK 2.54 (`webkit2gtk4.1-devel`), so the image needs no rustup. An RPM built against Fedora N installs on N and later, so `FEDORA` names the oldest release to support.
  - **The Tauri CLI comes from `cargo install`, not npm.** The npm package's prebuilt binary, run by Fedora's Node, now and then segfaulted on exit (139) after printing its result, which fails a `set -e` build at random: of two image builds, one passed `tauri --version` and the next didn't. `cargo install --locked tauri-cli` takes about 2.5 minutes, once per image.
  - **The package:** about 3.5 MB (9.4 MB installed): `/usr/bin/hermes-beaver-desktop`, a `hermes-beaver.desktop` entry, the icons and Tauri's GStreamer plugin for its asset protocol. It requires `libgtk-3.so.0` and `libwebkit2gtk-4.1.so.0`, so `dnf install ./…rpm` brings in `webkit2gtk4.1`. Unsigned and in no repository.
  - **`make desktop-test-fedora`** runs the crate's rustfmt, clippy and tests in the same image, for hosts without the WebKitGTK headers (susel has none).
  - **Checked** on a clean `fedora:44`: the RPM installed, and the app, under Xvfb with its settings pointing at `https://taskforce.idct.tech` and the token, showed the live dashboard. WebKitGTK's bubblewrap sandbox can't start in an unprivileged container, so that run used `WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1`; a desktop doesn't need it.
- **Not done:** a CI job that builds the RPM; signing it, or a repository for updates; aarch64.

## 17. A token per device, layouts for tablets and phones (2027-01-01)

The owner wants the dashboard on an Android phone and tablet too. The way in from outside stays §16's: Cloudflare, Caddy and the token.

- **One token per device.** `[web] token_file` holds one token per line, `name token` or just `token`, so a file from before works unchanged. A lost phone is shut out by removing its line, without entering a new token on every other device. A name is for people only: it's in the start-up line in the journal, and no request can use it. Any unusable line stops the web view, as a bad file did before; the message gives the line's number, never its contents. Every token is compared on each request, so the time doesn't tell which one matched.
  - Not separate users or a login page with sessions: one person reads one read-only page.
  - Read at start, as before. Adding or removing a device needs a restart of the unit, which open pages survive.
- **Three layouts in the one page**, by width, so the browser, the desktop app and Android share them:
  - from 960 px (a tablet on its side; 1200 px until now): the kiosk's grid;
  - 700 to 960 px (a tablet held upright): "Needs you" and the tasks at full width, then the finished tasks beside the system load and the animal. This used to be the phone's single column, stretched;
  - below 700 px: one column, "Needs you" first, with narrower margins and the header on one line.
- **Android: the Tauri app, not a second one.** `desktop/` became a library with a thin `main`, and [`desktop/gen/android`](desktop/gen/android) is its Android project, generated by `cargo tauri android init` and then edited. Everything in [`gateway.rs`](desktop/src/gateway.rs) is shared: the setup form, the address rules, the token kept from the page.
  - **The setup form goes in a header.** Android's web view doesn't pass on request bodies (wry always hands over an empty one), so [`android.js`](desktop/src/android.js) sends the form as `X-Setup-Form`.
  - **Links open off the UI thread.** The opener plugin waits for the UI thread, and `on_navigation` runs on it: called directly, the first tapped link froze the app.
  - **`targetSdk` 36, not 37.** An app that targets 37 can't reach LAN addresses until the user grants `ACCESS_LOCAL_NETWORK`; without it, connections just time out. Raising it means asking for that permission.
  - **The activity** keeps the screen on, holds phones (under 600 dp) upright, keeps the page clear of the system bars and the keyboard, and stops the page's timers while the app is in the background. No backup, because the settings hold the device's token.
  - **Checked** on emulators with Android 17, a Pixel 9 and a Pixel Tablet, with the release APK: setup with a wrong and a right token, both tablet orientations, a token removed while the app was open, a GitHub link and back, no requests in 30 s in the background, and HTTPS to `taskforce.idct.tech` (which refused a made-up token).
  - **Not done:** a CI job that builds the APK; push notifications; a check on a real phone.
