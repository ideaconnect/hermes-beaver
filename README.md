# hermes-beaver

A lightweight, full-screen dashboard that runs next to [Hermes Agent](https://github.com/NousResearch/hermes-agent) and shows what it is doing:

- current tasks and the queue (GitHub, Telegram, direct), each with the avatar of the agent working on it;
- what needs your feedback, and recently finished work;
- CPU, memory, disk and GPU load, with 30-minute sparklines;
- an ASCII animal, a beaver or a ground squirrel, whose mood follows the agent (working, napping, needs you, broken);
- a red banner when Hermes itself is unhealthy;
- a clock with ticking seconds, so you can tell at a glance that the screen isn't frozen;
- a read-only web page with the same dashboard, for the other computers and phones on your LAN, or from anywhere behind a reverse proxy;
- a desktop app ([Tauri](https://tauri.app), on the system's web view) that opens that page in a window of its own or full screen, with a token, and the same app for [Android phones and tablets](#android-app).

Hermes's cron gate scripts report what they hand to the agents and how it ended, with `hermes-beaver call sync` (see [REPORTING.md](REPORTING.md)). The model never reports anything: there is no MCP server and nothing about the dashboard in any prompt, so it costs no tokens.

By default it leaves the monitor alone. Optionally it dims the backlight over DDC/CI (`[brightness]`) and puts the monitor into standby on a schedule (`[display] enabled = true`, see [Monitor](#monitor)).

Written in Rust with [Slint](https://slint.dev): one binary of about 17 MB that idles at about 0% CPU and about 40 MB RSS (16 MB of it are the two frame buffers it shares with the compositor). It's a Wayland client. On a host with a monitor it runs in a kiosk session: [sway](https://swaywm.org) with no bar, no menus and no Xwayland, rendering on the GPU. Without one (or to keep the monitor for something else), deploy only the web view and watch it in a browser or the desktop app (`DEPLOY_KIOSK=no`, see [Deploying](#deploying)). The layout is drawn for a 1920x1080 logical screen: on a 1440p output give sway `scale 1.333333`, on 4K `scale 2`, and it stays the same, only sharper. [PLAN.md](PLAN.md) has the design; the [project board](https://github.com/orgs/ideaconnect/projects/7) tracks progress.

## Commands

```sh
hermes-beaver                  # the dashboard (full-screen)
hermes-beaver demo             # made-up data, cycling through scenarios
hermes-beaver demo --scenario busy|idle|overflow|broken|empty
hermes-beaver call <tool> ['<json>' | -]  # one tool call, for scripts (JSON defaults to {}; - reads stdin)
hermes-beaver display off|on|vacation   # switch the monitor, print one line
hermes-beaver web              # the dashboard as a read-only web page ([web] listen)
hermes-beaver web --demo [--scenario busy|…]   # the same on made-up data
```

Global options: `--config <path>` (default `~/.config/hermes-beaver/config.toml`) and `--store <path>` (default `~/.local/state/hermes-beaver/events.db`).

## Development

```sh
make test      # unit and integration tests
make lint      # rustfmt + clippy
make demo      # run the demo locally (works under WSLg)
make demo-web  # the web view on made-up data: http://127.0.0.1:8788/
make desktop   # the desktop app, a release build (see Desktop app)
make desktop-test  # its rustfmt, clippy and tests
make android-apk   # the Android app, a signed APK (see Android app)
make desktop-test-fedora  # the same in a Fedora container, for hosts without the WebKitGTK headers
make desktop-rpm   # the desktop app's RPM for Fedora (see Desktop app)
```

## Deploying

Deployment targets and per-host config live in `secrets/`, which is gitignored:

```sh
cp -r secrets.example/. secrets
$EDITOR secrets/deploy.env secrets/config.toml secrets/sway.conf
mkdir -p secrets/avatars && cp ~/somewhere/susel.png secrets/avatars/   # optional, see [agents]
make deploy
```

`make deploy` builds a release locally, copies it to the host, and runs [`deploy/install.sh`](deploy/install.sh) there as root. The script:
- installs `sway` and `ddcutil` (brightness), without recommended packages, so no Xwayland. Standby goes through sway's IPC socket;
- installs the binary, its systemd user unit, and the sway config [`deploy/sway.conf`](deploy/sway.conf) plus the host's `secrets/sway.conf` (outputs and modes), and the avatars from `secrets/avatars/` into `~/.config/hermes-beaver/avatars/`;
- replaces the display manager with the kiosk session: [`hermes-beaver-kiosk.service`](deploy/hermes-beaver-kiosk.service) runs sway on tty7 as the desktop user. LightDM is disabled and masked, so no X server starts. Sway starts the dashboard;
- installs and enables the web view's user unit, [`hermes-beaver-web.service`](deploy/hermes-beaver-web.service), and restarts it. Lingering starts it at boot, without sway. When the config names a `[web] token_file` that doesn't exist yet, it generates one: 64 hex characters, readable by root and the desktop user only;
- restarts sway only when its config changed, otherwise just the dashboard.

`make deploy` needs SSH as root to `DEPLOY_HOST`. To deploy onto the machine you build on, `make deploy-local` stages the same files in a temporary directory and runs `install.sh` through `sudo`; from `secrets/deploy.env` it reads only `DEPLOY_USER` and `DEPLOY_KIOSK`.

`DEPLOY_KIOSK=no` in `secrets/deploy.env` installs the web view only, for a host without a monitor or one you want back: no sway, no dashboard unit, no change to the display manager. A kiosk installed before is stopped and disabled (its files stay), so the screen falls back to the text console. `DEPLOY_KIOSK=yes` (the default) turns it on again.

Run it again at any time; it's idempotent. To go back to X: `systemctl disable --now hermes-beaver-kiosk && systemctl unmask lightdm && systemctl enable --now lightdm`, after reinstalling LightDM and a desktop if you removed them, and deploy a build with Slint's `backend-winit-x11`.

To connect Hermes, see [REPORTING.md](REPORTING.md): its gate scripts call `hermes-beaver call sync`; nothing is registered in Hermes itself.

## Configuration

Every key is optional:

```toml
timezone = "Europe/Warsaw"   # clock, schedule and `until` times; default: the host's zone

[hermes]
home = "~/.hermes"
agent_jobs = []              # cron job ids whose failures raise the health banner
heartbeat_max_age_secs = 180

[tasks]
stale_after_mins = 30        # Telegram/CLI tasks without updates show "stale?"
finished_rows = 8

[brightness]
method = "auto"              # auto: DDC/CI, else a dark overlay | ddc: DDC/CI only | dim | off
idle = 20
active = 80
active_secs = 60
exit_level = 80

[metrics]
disk = "auto"                # block device behind /

[display]
enabled = false              # true: switch the monitor on and off (see Monitor below)
off_at = "23:00"             # daily standby; both default to none (no schedule)
on_at = "09:00"              # leave it out to stay off until turned on

[ui]
renderer = "software"        # software (~40 MB RSS) | opengl (~110 MB, draws on the GPU); SLINT_BACKEND overrides
animal = "beaver"            # the ASCII animal: beaver | squirrel
animal_name = "Beaver"       # its panel's title (shown in capitals); default: the animal's name

[web]
listen = "127.0.0.1:8788"    # `hermes-beaver web`; set the LAN address to open it from other computers
token_file = "/etc/secrets/hermes-beaver-web.token"   # require a token from this file, one per device; default: none

[agents.susel]               # one table per agent id that reporters send as `agent`
name = "Suseł"               # shown in its rows; default: the id, capitalised
avatar = "~/.config/hermes-beaver/avatars/susel.png"   # PNG/JPEG/WebP up to 2 MB; default: its initial
```

### Agents

Rows with an `agent` show that agent's avatar in place of the source badge, round, at about 50 px (32 px under "Recently finished"), and its name in the row. Without an avatar, or when the file can't be read, they show the initial on a coloured disc. Avatars are read when the dashboard and the web view start: after changing one, `systemctl --user restart hermes-beaver hermes-beaver-web`. Small square images with transparent corners look best.

### Monitor

By default the dashboard never switches the monitor on or off: putting the monitor into standby and waking it again over the compositor proved unreliable (after a night's standby it could stay dark, with no signal). `[display] enabled = true` turns it on:
- the monitor goes into standby on the daily schedule (`off_at`, `on_at`) and on request: `hermes-beaver display off|on|vacation` (or `call display_off` with an `until`). Vacation keeps it off until `display on`;
- a key press or mouse move on the dashboard machine wakes it, until ten minutes pass without input;
- once a minute the dashboard reads the outputs' power back from sway and switches again when it doesn't match;
- the web view shows the screen's state.

Left alone (the default), `display_off`, `display_on` and `display_vacation` change and store nothing and fail with a message saying why (`call` and `display` exit with 2), and the times may stay in the file. When you turn switching on, the later of the schedule's last switch and the last request made before decides at once, so between `off_at` and `on_at` the monitor goes straight into standby. `call` reads the config on every run; the dashboard and the web view when they start (`systemctl --user restart hermes-beaver hermes-beaver-web`).

Brightness is separate: `[brightness] method = "off"` stops the DDC/CI dimming as well.

## Web view

`hermes-beaver web` serves the dashboard as a page for other computers and phones on the LAN, at the address in `[web] listen`. It's read-only: no buttons and no TLS of its own, so keep it on the LAN or behind a reverse proxy ([Outside the LAN](#outside-the-lan)). It runs as its own process, so it keeps working while the kiosk or sway is down, and it never writes to the store (reconciliation stays with the kiosk).

With `[web] token_file` set, every request must carry a token from that file: the [desktop app](#desktop-app) asks for it once and sends it as `Authorization: Bearer`, and a browser gets a sign-in prompt, where any user name and the token as the password let it in. Without `token_file` there's no login.

The file holds one token per line (at least 16 printable characters), with the device's name in front if you like; a line with just a token, as `make deploy` generates it, is fine too, and comments aren't allowed. Give each device its own, so a lost phone can be shut out while the others stay signed in:

```text
0123456789abcdef…
phone fedcba9876543210…
tablet 00112233445566…
```

```sh
F=/etc/secrets/hermes-beaver-web.token
echo "phone $(openssl rand -hex 32)" | sudo tee -a $F      # let a device in
sudo sed -i '/^phone /d' $F                                # shut it out
systemctl --user restart hermes-beaver-web                 # after either
sudo awk '$1 == "phone" {printf "%s", $2}' $F | qrencode -t ansiutf8   # its token as a QR code, to copy with a phone's camera
```

The file is read when the web view starts, and the start-up line in the journal names the devices. If it can't be read, holds no token or has a line that isn't one, the web view doesn't start, rather than open up.

The page shows what the kiosk shows, plus:
- **Full lists** instead of "+N more" (finished tasks still stop at `finished_rows`). From 960 px wide (a tablet on its side) it uses the kiosk's grid. From 700 px (a tablet held upright) "Needs you" and the tasks take the full width, above the finished tasks beside the system load and the animal. Narrower, a phone, it's one column with "Needs you" first.
- The **monitor's state**: "Screen on until 23:00", "Screen in standby until 09:00", "Screen off: vacation". It's the requested and scheduled state: a key press on the dashboard machine can light the screen for a while without changing it.
- **Links** to GitHub on a task's issue or PR (only `https://github.com/` links; titles stay masked).
- The host's time, and how old the data is: amber after 30 s without an update, "*name* not responding" after 2 minutes. The browser tab's title counts what needs you, `(2) Beaver · hermes`, and gets a `⚠` while the health banner is up.

The page polls `/state.json` every 5 s. That JSON is the page's own feed, not an API: its shape changes with the page. Scripts use `call`. After a deploy, open pages reload themselves. The agents' avatars come from `/avatar/ID`, behind the token like everything else.

It answers only to an IP address or a LAN name (a single label such as `hermes`, or `*.local`, `*.lan`, `*.home`, `*.home.arpa`, `*.internal`). A request under any other host name, which is what DNS rebinding from a web page looks like, gets 403.

### Outside the LAN

The web view speaks plain HTTP, so it goes on the internet only behind a reverse proxy that adds TLS, and only with `[web] token_file` set: the token is the one login. The proxy must send the upstream's address as `Host`. With Caddy:

```caddyfile
taskforce.example.com {
	reverse_proxy 192.168.1.10:8788 {
		header_up Host {upstream_hostport}
	}
}
```

Everything it serves is `Cache-Control: no-store` or `private`, so a CDN in front (Cloudflare, say) keeps none of it for requests without the token. Open `https://taskforce.example.com/` in a browser (any user name, the token as password) or enter that address in the desktop app.

## Desktop app

[`desktop/`](desktop/) opens the web view in a window of its own: a [Tauri](https://tauri.app) app on the system's web view (WebKitGTK on Linux, WebView2 on Windows, WKWebView on macOS), so no browser ships with it. It's a crate and workspace of its own: the dashboard's build doesn't change.

- **First launch** asks for the dashboard's address (`[web] listen`, e.g. `susel:8788`, or the reverse proxy's name, e.g. `taskforce.example.com`) and token (the contents of `[web] token_file`; empty when the web view has none). It checks both against the dashboard before keeping them in the app's settings, `~/.config/tech.idct.hermes-beaver/settings.json` (mode 0600; `%APPDATA%\tech.idct.hermes-beaver\` on Windows). When the token stops working, it asks again; when the dashboard can't be reached, it says so and retries every 10 s.
- **Address without a scheme:** an IP address or a LAN name (as the web view accepts them) gets `http://`, any other name `https://`, so the token doesn't go out in plain text by default. Type `http://` yourself for a plain-HTTP name outside the LAN, a VPN's say.
- **Keys:** F11 toggles full screen, Esc leaves it, Ctrl+, opens the settings. It starts the way the window was last time; `--fullscreen` and `--windowed` override that, `--setup` asks for the address and token again.
- **Links** to GitHub open in your browser; the window never leaves the dashboard.
- **How:** the window loads `beaver://localhost/`, which the app answers itself: its own setup page, or the dashboard's page fetched with the token. So the page is the one a browser gets, and it never sees the token. The app defines no Tauri commands or capabilities.
- **Icon:** the web view's favicon, [`web/favicon.svg`](web/favicon.svg), in the sizes each system wants (`desktop/icons/`, made with `cargo tauri icon`).

Building needs Rust and, on Linux, the web view's headers (Debian/Ubuntu: `sudo apt install libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev libjavascriptcoregtk-4.1-dev`; Fedora: `sudo dnf install webkit2gtk4.1-devel gtk3-devel libsoup3-devel javascriptcoregtk4.1-devel librsvg2-devel`). Without them, `make desktop-test-fedora` runs the crate's checks in a container. At run time it needs `libwebkit2gtk-4.1-0` on Debian and Ubuntu, `webkit2gtk4.1` on Fedora, and WebView2 on Windows (part of Windows 11; Tauri's Windows installers fetch it where it's missing); macOS has its web view already.

```sh
make desktop                       # desktop/target/release/hermes-beaver-desktop (about 9 MB)
cargo install tauri-cli --version "^2" --locked
cd desktop && cargo tauri build    # installers with a launcher entry and the icon: .deb, .rpm and AppImage on Linux, .msi and setup.exe on Windows, .app and .dmg on macOS
```

Build each system's installers on that system, except Fedora's RPM, which any Linux host with Docker makes:

```sh
make desktop-rpm             # desktop/dist/hermes-beaver-*.x86_64.rpm, built in a fedora:44 container
make desktop-rpm FEDORA=45   # against a later release (an RPM installs on the release it was built on and later)
```

It links against Fedora's own WebKitGTK and glibc ([`desktop/fedora/`](desktop/fedora/)): the image has Fedora's Rust, the WebKitGTK headers and the Tauri CLI, compiled into it with `cargo install` (several minutes, once per image). The image and the volume with Cargo's cache, both named `hermes-beaver-desktop-fedora44` (after `FEDORA`), are reused by later runs and take about 7 GB together; `docker image rm` and `docker volume rm` them to get the space back. The RPM is about 3.5 MB and requires only `libgtk-3.so.0` and `libwebkit2gtk-4.1.so.0`. On the Fedora machine:

```sh
sudo dnf install ./hermes-beaver-*.x86_64.rpm   # pulls in webkit2gtk4.1; a local file, so dnf skips the OpenPGP check
hermes-beaver-desktop                           # or "hermes-beaver" in the app menu
```

It isn't signed and comes from no repository, so updates are by hand: a build with a higher `version` (in `desktop/Cargo.toml`) installs over the old one with the same command; one with the same version needs `sudo dnf reinstall`.

## Android app

The desktop app built for Android: the same page, setup form, address rules and live updates, on the phone's own web view. Install the APK on your own devices; it isn't on Google Play.

- **First launch** asks for the address and token, as on a desktop. Give each device [its own token](#web-view); the QR code there saves typing it. The link under the dashboard changes either later.
- **Phones** stay upright; tablets turn. The page picks its layout by width.
- **The screen stays on** while the app is in front. In the background it asks for nothing, and it updates at once when you come back.
- **Links** to GitHub open in the browser or GitHub's app.
- **Updates:** changes to the page arrive with the dashboard's deploy. Changes to the app itself need a new APK.

```sh
rustup target add aarch64-linux-android
cargo install tauri-cli --version "^2" --locked
make android-apk                                      # desktop/dist/hermes-beaver.apk
make android-apk ANDROID_TARGETS="aarch64 x86_64"     # one that runs on the emulator too
adb install -r desktop/dist/hermes-beaver.apk
```

It needs the Android SDK (platform 37) with an NDK, in `~/Android/Sdk` unless `ANDROID_HOME` says otherwise, and a JDK (Android Studio's is found by itself). The first build makes the signing key, `secrets/android.jks`, and its password, `secrets/android.properties`. Keep a copy of both: with another key, Android refuses the update until you uninstall the app, which forgets the address and token.

From the emulator, a web view on the build machine (`make demo-web`) is at `10.0.2.2:8788`.
