//! Configuration from `~/.config/hermes-beaver/config.toml`.
//!
//! Every key is optional. A missing file means all defaults. Unknown keys are
//! rejected so that typos don't silently fall back to defaults.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use chrono::NaiveTime;
use serde::Deserialize;

use crate::display::{Monitor, Schedule};

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// IANA time zone for the clock, the monitor schedule and `until` times, e.g.
    /// "Europe/Warsaw". Unset: the host's zone.
    pub timezone: Option<String>,
    pub hermes: HermesConfig,
    pub tasks: TasksConfig,
    pub brightness: BrightnessConfig,
    pub metrics: MetricsConfig,
    pub display: DisplayConfig,
    pub ui: UiConfig,
    pub web: WebConfig,
    /// Who works on tasks, keyed by the id reporters send as `agent` (e.g. `susel`).
    pub agents: BTreeMap<String, AgentConfig>,
}

/// One agent: the name shown next to its tasks and its avatar.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentConfig {
    /// Shown next to its tasks. Unset: the id with a capital first letter.
    pub name: Option<String>,
    /// A PNG or JPEG, ideally square; transparent corners keep it round on any
    /// background. A leading `~/` is expanded. Unset or unreadable: its initial in a circle.
    pub avatar: Option<String>,
}

/// Largest avatar file the dashboard loads (the web view serves it from memory).
pub const MAX_AVATAR_BYTES: u64 = 2 * 1024 * 1024;

/// `hermes-beaver web`, the read-only page for other computers.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WebConfig {
    /// Address and port to listen on. The default is reachable from this machine
    /// only; set the LAN address to open it from others.
    pub listen: String,
    /// A file holding the tokens, one per device; every request must carry one of
    /// them: the app sends it as a bearer token, a browser as the password of its
    /// sign-in prompt. Unset: no token. Read when `web` starts; a leading `~/` is
    /// expanded.
    pub token_file: Option<String>,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            listen: "127.0.0.1:8788".into(),
            token_file: None,
        }
    }
}

/// One device's token, so that a lost phone can be shut out by removing its line.
#[derive(Clone, PartialEq, Eq)]
pub struct DeviceToken {
    /// Whose it is, for people only; empty for a line with just a token.
    pub name: String,
    pub token: String,
}

/// Shorter tokens could be guessed: the web view doesn't limit attempts.
pub const MIN_TOKEN_LEN: usize = 16;

/// The monitor's power: whether the dashboard switches it at all, and a daily standby.
/// Times are "HH:MM"; either may be left out.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DisplayConfig {
    /// `true`: the dashboard switches the monitor on and off, on the schedule, on a
    /// request (`display off|on|vacation`) and on input. `false` (the default):
    /// standby and wake over the compositor left the monitor dark too often, so it
    /// never does; the times may stay in the file for when it's turned on.
    pub enabled: bool,
    pub off_at: Option<String>,
    pub on_at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Renderer {
    /// CPU rasteriser: ~40 MB RSS on the target (16 MB of it the frame buffers shared with
    /// the compositor), same CPU as OpenGL at this refresh rate.
    Software,
    /// OpenGL (femtovg): ~110 MB RSS on the target.
    Opengl,
}

/// The ASCII animal in the bottom-right panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Animal {
    Beaver,
    /// A ground squirrel at a laptop, from the art on idct.tech.
    Squirrel,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct UiConfig {
    /// `SLINT_BACKEND` in the environment overrides this.
    pub renderer: Renderer,
    pub animal: Animal,
    /// Title of the animal's panel. Unset: the animal's own name.
    pub animal_name: Option<String>,
}

impl Default for UiConfig {
    fn default() -> Self {
        Self {
            renderer: Renderer::Software,
            animal: Animal::Beaver,
            animal_name: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HermesConfig {
    /// Hermes home directory; a leading `~/` is expanded.
    pub home: String,
    /// Cron job ids whose executions feed the health rules. Host-specific.
    pub agent_jobs: Vec<String>,
    pub heartbeat_max_age_secs: u64,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TasksConfig {
    pub stale_after_mins: u64,
    pub finished_rows: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BrightnessMethod {
    /// DDC/CI, else `dim`.
    Auto,
    Ddc,
    /// The dashboard dims itself with an overlay. `gamma` is the name from the X11
    /// days, when this was the RandR gamma ramp.
    #[serde(alias = "gamma")]
    Dim,
    Off,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BrightnessConfig {
    pub method: BrightnessMethod,
    pub idle: u8,
    pub active: u8,
    pub active_secs: u64,
    pub exit_level: u8,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MetricsConfig {
    /// Block device to watch, or "auto" for the device behind `/`.
    pub disk: String,
}

impl Default for HermesConfig {
    fn default() -> Self {
        Self {
            home: "~/.hermes".into(),
            agent_jobs: Vec::new(),
            heartbeat_max_age_secs: 180,
        }
    }
}

impl Default for TasksConfig {
    fn default() -> Self {
        Self {
            stale_after_mins: 30,
            finished_rows: 8,
        }
    }
}

impl Default for BrightnessConfig {
    fn default() -> Self {
        Self {
            method: BrightnessMethod::Auto,
            idle: 20,
            active: 80,
            active_secs: 60,
            exit_level: 80,
        }
    }
}

impl Default for MetricsConfig {
    fn default() -> Self {
        Self {
            disk: "auto".into(),
        }
    }
}

impl Config {
    /// Loads `path`, or the default location when `None`. A missing file at the
    /// default location yields defaults; a missing explicit path is an error.
    pub fn load(path: Option<&Path>) -> Result<Self> {
        let (path, explicit) = match path {
            Some(p) => (p.to_path_buf(), true),
            None => match default_path() {
                Some(p) => (p, false),
                None => return Ok(Self::default()),
            },
        };
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !explicit => {
                return Ok(Self::default());
            }
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        Self::parse(&text).with_context(|| format!("in {}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let config: Self = toml::from_str(text)?;
        config.validate()?;
        Ok(config)
    }

    fn validate(&self) -> Result<()> {
        let b = &self.brightness;
        for (name, value) in [
            ("idle", b.idle),
            ("active", b.active),
            ("exit_level", b.exit_level),
        ] {
            ensure!(
                value <= 100,
                "brightness.{name} must be 0..=100, got {value}"
            );
        }
        ensure!(
            self.tasks.finished_rows > 0,
            "tasks.finished_rows must be > 0"
        );
        let schedule = self.try_schedule()?;
        ensure!(
            schedule.off_at.is_none() || schedule.off_at != schedule.on_at,
            "display.off_at and display.on_at must differ"
        );
        self.web_listen()?;
        for (id, a) in &self.agents {
            ensure!(
                is_agent_id(id),
                "agents.{id}: ids are 1-32 characters a-z, 0-9, - or _ (what reporters send as `agent`)"
            );
            ensure!(
                a.name.as_deref().is_none_or(|n| !n.trim().is_empty()),
                "agents.{id}.name must not be empty"
            );
        }
        if let Some(tz) = &self.timezone {
            ensure!(
                !tz.is_empty() && !tz.starts_with('/') && !tz.contains(".."),
                "timezone must be an IANA name like \"Europe/Warsaw\", got {tz:?}"
            );
            ensure!(
                Path::new(ZONEINFO).join(tz).is_file(),
                "timezone {tz:?} not found in {ZONEINFO}"
            );
        }
        Ok(())
    }

    /// `[web] listen` as an address.
    pub fn web_listen(&self) -> Result<SocketAddr> {
        let l = self.web.listen.trim();
        l.parse().map_err(|_| {
            anyhow::anyhow!(
                "web.listen must be an IP address and port like \"192.168.1.10:8788\", got {l:?}"
            )
        })
    }

    /// The tokens from `[web] token_file`, or `None` when that's unset: one per line,
    /// `name token` or just `token`. A file that can't be read, holds no token or has
    /// an unusable line is an error, so the page never opens up because a file went
    /// missing.
    pub fn web_tokens(&self) -> Result<Option<Vec<DeviceToken>>> {
        let Some(file) = &self.web.token_file else {
            return Ok(None);
        };
        let path = expand_tilde(file.trim(), dirs::home_dir());
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading web.token_file {}", path.display()))?;
        let mut tokens = Vec::new();
        for (i, line) in text.lines().enumerate() {
            // Messages name the line, never its contents: they end up in the journal.
            let at = || format!("web.token_file {}, line {}", path.display(), i + 1);
            let words: Vec<&str> = line.split_whitespace().collect();
            let (name, token) = match words[..] {
                [] => continue,
                [token] => ("", token),
                [name, token] => (name, token),
                _ => bail!("{}: expected \"name token\" or just a token", at()),
            };
            ensure!(
                token.len() >= MIN_TOKEN_LEN,
                "{}: a token must have at least {MIN_TOKEN_LEN} characters",
                at()
            );
            ensure!(
                token.bytes().all(|b| b.is_ascii_graphic()),
                "{}: a token must be printable ASCII",
                at()
            );
            tokens.push(DeviceToken {
                name: name.to_owned(),
                token: token.to_owned(),
            });
        }
        ensure!(
            !tokens.is_empty(),
            "web.token_file {} holds no token",
            path.display()
        );
        Ok(Some(tokens))
    }

    /// The monitor's daily schedule (validated at load).
    pub fn schedule(&self) -> Schedule {
        self.try_schedule().unwrap_or_default()
    }

    /// `[display]`: whether the dashboard switches the monitor, and its schedule.
    pub fn monitor(&self) -> Monitor {
        Monitor {
            enabled: self.display.enabled,
            schedule: self.schedule(),
        }
    }

    fn try_schedule(&self) -> Result<Schedule> {
        let parse = |key: &str, v: &Option<String>| -> Result<Option<NaiveTime>> {
            match v.as_deref().map(str::trim) {
                None | Some("") => Ok(None),
                Some(t) => match NaiveTime::parse_from_str(t, "%H:%M") {
                    Ok(t) => Ok(Some(t)),
                    Err(_) => bail!("display.{key} must be a time like \"23:00\", got {t:?}"),
                },
            }
        };
        Ok(Schedule {
            off_at: parse("off_at", &self.display.off_at)?,
            on_at: parse("on_at", &self.display.on_at)?,
        })
    }

    /// Makes `timezone` the process's local zone (chrono reads `TZ`). Call it first
    /// thing in `main`, while the process is still single-threaded.
    pub fn apply_timezone(&self) {
        if let Some(tz) = &self.timezone {
            // SAFETY: called before any thread is spawned, so nothing reads the
            // environment concurrently.
            unsafe { std::env::set_var("TZ", tz) };
        }
    }

    /// The name shown for an agent id: `[agents.ID] name`, else the id with a capital
    /// first letter. Empty for no agent.
    pub fn agent_name(&self, id: &str) -> String {
        if let Some(n) = self.agents.get(id).and_then(|a| a.name.as_deref()) {
            return n.trim().to_owned();
        }
        let mut c = id.chars();
        c.next()
            .map(|f| f.to_uppercase().chain(c).collect())
            .unwrap_or_default()
    }

    /// The avatar files of the agents that have one, `~/` expanded.
    pub fn avatar_paths(&self) -> Vec<(String, PathBuf)> {
        self.agents
            .iter()
            .filter_map(|(id, a)| {
                let p = a.avatar.as_deref()?.trim();
                (!p.is_empty()).then(|| (id.clone(), expand_tilde(p, dirs::home_dir())))
            })
            .collect()
    }

    /// The Hermes home directory with `~/` expanded.
    #[allow(dead_code)] // used by the Hermes readers (issue #24)
    pub fn hermes_home(&self) -> PathBuf {
        expand_tilde(&self.hermes.home, dirs::home_dir())
    }
}

const ZONEINFO: &str = "/usr/share/zoneinfo";

fn default_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("hermes-beaver").join("config.toml"))
}

/// What `[agents]` is keyed by, and what the store accepts as `agent`.
pub fn is_agent_id(id: &str) -> bool {
    (1..=32).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

fn expand_tilde(path: &str, home: Option<PathBuf>) -> PathBuf {
    match (path.strip_prefix("~/"), home) {
        (Some(rest), Some(home)) => home.join(rest),
        _ if path == "~" => dirs::home_dir().unwrap_or_else(|| PathBuf::from(path)),
        _ => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        assert_eq!(Config::parse("").unwrap(), Config::default());
    }

    #[test]
    fn missing_explicit_file_is_an_error() {
        let missing = Path::new("/nonexistent/hermes-beaver/config.toml");
        assert!(Config::load(Some(missing)).is_err());
    }

    #[test]
    fn partial_file_is_merged_with_defaults() {
        let c = Config::parse(
            r#"
            [hermes]
            agent_jobs = ["a1", "b2"]

            [brightness]
            idle = 10
            "#,
        )
        .unwrap();
        assert_eq!(c.hermes.agent_jobs, vec!["a1", "b2"]);
        assert_eq!(c.hermes.home, "~/.hermes");
        assert_eq!(c.hermes.heartbeat_max_age_secs, 180);
        assert_eq!(c.brightness.idle, 10);
        assert_eq!(c.brightness.active, 80);
        assert_eq!(c.brightness.method, BrightnessMethod::Auto);
        assert_eq!(c.tasks, TasksConfig::default());
        assert_eq!(c.metrics.disk, "auto");
    }

    #[test]
    fn brightness_method_parses() {
        let c = Config::parse("[brightness]\nmethod = \"dim\"").unwrap();
        assert_eq!(c.brightness.method, BrightnessMethod::Dim);
        let c = Config::parse("[brightness]\nmethod = \"gamma\"").unwrap();
        assert_eq!(
            c.brightness.method,
            BrightnessMethod::Dim,
            "the old name still works"
        );
        assert!(Config::parse("[brightness]\nmethod = \"laser\"").is_err());
    }

    #[test]
    fn renderer_defaults_to_software() {
        assert_eq!(Config::default().ui.renderer, Renderer::Software);
        let c = Config::parse("[ui]\nrenderer = \"opengl\"").unwrap();
        assert_eq!(c.ui.renderer, Renderer::Opengl);
    }

    #[test]
    fn animal_defaults_to_the_beaver() {
        assert_eq!(Config::default().ui.animal, Animal::Beaver);
        assert_eq!(Config::default().ui.animal_name, None);
        let c = Config::parse("[ui]\nanimal = \"squirrel\"\nanimal_name = \"Suseł\"").unwrap();
        assert_eq!(c.ui.animal, Animal::Squirrel);
        assert_eq!(c.ui.animal_name.as_deref(), Some("Suseł"));
        assert!(Config::parse("[ui]\nanimal = \"unicorn\"").is_err());
    }

    #[test]
    fn unknown_keys_are_rejected() {
        let err = Config::parse("[tasks]\nstale_after_minutes = 5").unwrap_err();
        assert!(format!("{err:#}").contains("stale_after_minutes"));
    }

    #[test]
    fn out_of_range_brightness_is_rejected() {
        assert!(Config::parse("[brightness]\nactive = 150").is_err());
    }

    #[test]
    fn display_schedule_parses_and_validates() {
        assert_eq!(Config::default().schedule(), Schedule::default());
        let c = Config::parse("[display]\noff_at = \"23:00\"\non_at = \"09:00\"").unwrap();
        assert_eq!(
            c.schedule(),
            Schedule {
                off_at: NaiveTime::from_hms_opt(23, 0, 0),
                on_at: NaiveTime::from_hms_opt(9, 0, 0),
            }
        );
        let only_off = Config::parse("[display]\noff_at = \"22:30\"").unwrap();
        assert_eq!(only_off.schedule().on_at, None);
        let err = |text: &str| format!("{:#}", Config::parse(text).unwrap_err());
        assert!(err("[display]\noff_at = \"11pm\"").contains("like \"23:00\""));
        assert!(err("[display]\noff_at = \"09:00\"\non_at = \"09:00\"").contains("must differ"));
    }

    #[test]
    fn the_monitor_can_be_left_alone() {
        assert!(!Config::default().display.enabled, "left alone by default");
        assert_eq!(
            Config::default().monitor(),
            Monitor {
                enabled: false,
                ..Monitor::default()
            }
        );
        let c = Config::parse("[display]\nenabled = false\noff_at = \"23:00\"\non_at = \"09:00\"")
            .unwrap();
        let m = c.monitor();
        assert!(!m.enabled);
        assert_eq!(
            m.schedule.off_at,
            NaiveTime::from_hms_opt(23, 0, 0),
            "the times stay for later"
        );
        assert!(
            Config::parse("[display]\nenabled = true")
                .unwrap()
                .monitor()
                .enabled
        );
        assert!(Config::parse("[display]\nenabled = \"no\"").is_err());
    }

    #[test]
    fn agents_have_names_and_avatars() {
        let c = Config::parse(
            r#"
            [agents.susel]
            name = "Suseł"
            avatar = "~/avatars/susel.png"

            [agents.adam]
            "#,
        )
        .unwrap();
        assert_eq!(c.agent_name("susel"), "Suseł");
        assert_eq!(c.agent_name("adam"), "Adam", "the id, capitalised");
        assert_eq!(c.agent_name("zygfryd"), "Zygfryd", "not configured");
        assert_eq!(c.agent_name(""), "");
        let paths = c.avatar_paths();
        assert_eq!(paths.len(), 1);
        assert_eq!(paths[0].0, "susel");
        assert!(paths[0].1.ends_with("avatars/susel.png"));
        assert!(!paths[0].1.starts_with("~"));
        for bad in [
            "[agents.Susel]",
            "[agents.\"a b\"]",
            "[agents.x]\nname = \" \"",
            "[agents.x]\nicon = \"y\"",
        ] {
            assert!(Config::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn web_listen_defaults_to_this_machine_only() {
        let c = Config::default();
        assert_eq!(c.web_listen().unwrap(), "127.0.0.1:8788".parse().unwrap());
        let c = Config::parse("[web]\nlisten = \"192.168.87.75:8788\"").unwrap();
        assert_eq!(c.web_listen().unwrap().port(), 8788);
        let err = |text: &str| format!("{:#}", Config::parse(text).unwrap_err());
        assert!(err("[web]\nlisten = \"susel:8788\"").contains("IP address and port"));
        assert!(err("[web]\nlisten = \"192.168.87.75\"").contains("IP address and port"));
    }

    #[test]
    fn web_tokens_come_from_their_file() {
        assert!(Config::default().web_tokens().unwrap().is_none());
        let dir = std::env::temp_dir().join(format!("hb-token-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let with = |name: &str, text: &str| {
            let path = dir.join(name);
            std::fs::write(&path, text).unwrap();
            let mut c = Config::default();
            c.web.token_file = Some(path.display().to_string());
            c.web_tokens().map(|tokens| {
                tokens
                    .expect("a token file always asks for a token")
                    .into_iter()
                    .map(|t| (t.name, t.token))
                    .collect::<Vec<_>>()
            })
        };
        let pair = |name: &str, token: &str| (name.to_owned(), token.to_owned());
        assert_eq!(
            with("one", "  0123456789abcdef0123\n").unwrap(),
            [pair("", "0123456789abcdef0123")],
            "a file with just a token, as install.sh writes it"
        );
        assert_eq!(
            with(
                "devices",
                "0123456789abcdef0123\n\nphone  aaaaaaaaaaaaaaaaaaaa\r\ntablet\tbbbbbbbbbbbbbbbbbbbb"
            )
            .unwrap(),
            [
                pair("", "0123456789abcdef0123"),
                pair("phone", "aaaaaaaaaaaaaaaaaaaa"),
                pair("tablet", "bbbbbbbbbbbbbbbbbbbb"),
            ]
        );
        let err = |r: Result<Vec<(String, String)>>| format!("{:#}", r.unwrap_err());
        assert!(err(with("short", "abc\n")).contains("at least 16"));
        assert!(err(with("empty", "")).contains("holds no token"));
        assert!(err(with("blank", " \n\n")).contains("holds no token"));
        assert!(err(with("ascii", "phone 0123456789abcdefż")).contains("printable ASCII"));
        // One bad line stops the web view, and the message doesn't repeat it.
        let bad = err(with(
            "bad",
            "0123456789abcdef0123\nmy phone 0123456789abcdef",
        ));
        assert!(
            bad.contains("line 2") && bad.contains("name token"),
            "{bad}"
        );
        assert!(!bad.contains("0123456789abcdef"), "{bad}");
        let mut missing = Config::default();
        missing.web.token_file = Some(dir.join("missing").display().to_string());
        assert!(
            format!("{:#}", missing.web_tokens().err().unwrap()).contains("reading web.token_file")
        );
        let parsed = Config::parse("[web]\ntoken_file = \"/etc/secrets/t\"").unwrap();
        assert_eq!(parsed.web.token_file.as_deref(), Some("/etc/secrets/t"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn timezone_must_exist() {
        if !Path::new(ZONEINFO).join("UTC").is_file() {
            return; // no tz database on this machine
        }
        assert!(Config::parse("timezone = \"UTC\"").is_ok());
        let err = |text: &str| format!("{:#}", Config::parse(text).unwrap_err());
        assert!(err("timezone = \"Mars/Olympus\"").contains("not found"));
        assert!(err("timezone = \"../etc/passwd\"").contains("IANA name"));
    }

    #[test]
    fn tilde_is_expanded() {
        let home = Some(PathBuf::from("/home/u"));
        assert_eq!(
            expand_tilde("~/.hermes", home.clone()),
            PathBuf::from("/home/u/.hermes")
        );
        assert_eq!(expand_tilde("/abs", home), PathBuf::from("/abs"));
    }
}
