//! hermes-beaver-desktop: the dashboard's web view in a window of its own, on the
//! system's web view (WebKitGTK, WebView2, WKWebView, Android's) through Tauri. On
//! Android it's an app; `gen/android` has its activity.
//!
//! The window loads `beaver://localhost/`, which [`gateway`] answers: the app's
//! setup page, or the dashboard fetched with the token. No Tauri commands and no
//! capabilities are defined, so the page gets no access to the app beyond what
//! the gateway serves.

mod gateway;
mod pages;
mod settings;

use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager, Url, WebviewUrl, WebviewWindowBuilder};
#[cfg(target_os = "android")]
use tauri_plugin_opener::OpenerExt;

use gateway::{Effect, Gateway, Http};

const SCHEME: &str = "beaver";
const WINDOW: &str = "main";
#[cfg(desktop)]
const SCRIPT: &str = include_str!("keys.js");
#[cfg(target_os = "android")]
const SCRIPT: &str = include_str!("android.js");

#[cfg(desktop)]
const HELP: &str = "\
hermes-beaver-desktop: hermes-beaver's web view in a window of its own

Usage: hermes-beaver-desktop [--setup] [--fullscreen | --windowed]

  --setup       ask for the dashboard's address and token again
  --fullscreen  start full screen (default: as the window was last time)
  --windowed    start in a window
  -h, --help    this help
  -V, --version the version

In the window: F11 full screen, Esc leaves it, Ctrl+, the settings.
";

#[derive(Default)]
struct Args {
    setup: bool,
    #[cfg(desktop)]
    fullscreen: Option<bool>,
}

#[cfg(desktop)]
fn parse_args(args: impl Iterator<Item = String>) -> Result<Option<Args>, String> {
    let mut parsed = Args::default();
    for arg in args {
        match arg.as_str() {
            "--setup" => parsed.setup = true,
            "--fullscreen" => parsed.fullscreen = Some(true),
            "--windowed" => parsed.fullscreen = Some(false),
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("hermes-beaver-desktop {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(Some(parsed))
}

/// The address of a path on the `beaver` protocol, as this platform's web view
/// names it.
fn app_url(path: &str) -> Url {
    let origin = if cfg!(any(windows, target_os = "android")) {
        "http://beaver.localhost"
    } else {
        "beaver://localhost"
    };
    Url::parse(&format!("{origin}{path}")).expect("a valid path")
}

/// Whether the window may show `url`: only the app's own protocol.
fn is_ours(url: &Url) -> bool {
    let base = app_url("/");
    url.scheme() == base.scheme() && url.host_str() == base.host_str()
}

/// The dashboard links tasks to GitHub, and only there: those open in the
/// system's browser (or GitHub's app). Anything else is ignored.
fn open_outside(app: &AppHandle, url: &Url) {
    if url.scheme() != "https" || url.host_str() != Some("github.com") {
        eprintln!("hermes-beaver-desktop: not opening {url}");
        return;
    }
    let (app, url) = (app.clone(), url.clone());
    // On Android the opener waits for the UI thread, which is the one calling here.
    std::thread::spawn(move || {
        if let Err(e) = open_in_browser(&app, url.as_str()) {
            eprintln!("hermes-beaver-desktop: opening {url}: {e}");
        }
    });
}

#[cfg(target_os = "android")]
fn open_in_browser(app: &AppHandle, url: &str) -> Result<(), tauri_plugin_opener::Error> {
    app.opener().open_url(url, None::<&str>)
}

#[cfg(not(target_os = "android"))]
fn open_in_browser(_app: &AppHandle, url: &str) -> std::io::Result<()> {
    open::that_detached(url)
}

fn apply(app: &AppHandle, effects: Vec<Effect>) {
    let Some(window) = app.get_webview_window(WINDOW) else {
        return;
    };
    for effect in effects {
        match effect {
            // Nothing asks for it on Android.
            #[cfg(mobile)]
            Effect::Fullscreen(_) => {}
            #[cfg(desktop)]
            Effect::Fullscreen(to) => {
                let now = window.is_fullscreen().unwrap_or(false);
                let want = to.unwrap_or(!now);
                if want != now {
                    let _ = window.set_fullscreen(want);
                }
                app.state::<Gateway>().remember_fullscreen(want);
            }
            Effect::Navigate(path) => {
                let _ = window.navigate(app_url(path));
            }
        }
    }
}

#[cfg(desktop)]
fn args() -> Args {
    match parse_args(std::env::args().skip(1)) {
        Ok(Some(args)) => args,
        Ok(None) => std::process::exit(0),
        Err(e) => {
            eprintln!("hermes-beaver-desktop: {e}\n\n{HELP}");
            std::process::exit(2);
        }
    }
}

#[cfg(mobile)]
fn args() -> Args {
    Args::default()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let args = args();
    let builder = tauri::Builder::default();
    // For `open_outside` only: without a capability no page may call it, and links
    // stay with `on_navigation`.
    #[cfg(target_os = "android")]
    let builder = builder.plugin(
        tauri_plugin_opener::Builder::new()
            .open_js_links_on_click(false)
            .build(),
    );
    builder
        .register_asynchronous_uri_scheme_protocol(SCHEME, |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            // The dashboard may take a while to answer: never on the UI thread.
            std::thread::spawn(move || {
                let (response, effects) = app.state::<Gateway>().handle(&request);
                responder.respond(response);
                apply(&app, effects);
            });
        })
        .setup(move |app| {
            let path = app.path().app_config_dir()?.join("settings.json");
            let gateway = Gateway::new(path, Box::new(Http::new()));
            let settings = gateway.settings();
            app.manage(gateway);
            let start = if args.setup || !settings.configured() {
                "/__app/setup"
            } else {
                "/"
            };
            let (on_link, on_new_window) = (app.handle().clone(), app.handle().clone());
            let window =
                WebviewWindowBuilder::new(app, WINDOW, WebviewUrl::CustomProtocol(app_url(start)))
                    .initialization_script(SCRIPT)
                    .on_navigation(move |url| {
                        let ours = is_ours(url);
                        if !ours {
                            open_outside(&on_link, url);
                        }
                        ours
                    })
                    .on_new_window(move |url, _features| {
                        open_outside(&on_new_window, &url);
                        NewWindowResponse::Deny
                    });
            #[cfg(desktop)]
            let window = window
                .title("hermes-beaver")
                .inner_size(1440.0, 900.0)
                .min_inner_size(480.0, 360.0)
                .fullscreen(args.fullscreen.unwrap_or(settings.fullscreen))
                // "(2) Beaver · susel": the page's title, in the task bar too.
                .on_document_title_changed(|window, title| {
                    let _ = window.set_title(&title);
                });
            window.build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("hermes-beaver-desktop failed to start");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_pages_load_in_the_window() {
        assert!(is_ours(&app_url("/")));
        assert!(is_ours(&app_url("/__app/setup?e=token")));
        for other in [
            "https://github.com/o/r/issues/1",
            "http://susel:8788/",
            "beaver://elsewhere/",
            "http://localhost/",
        ] {
            assert!(!is_ours(&Url::parse(other).unwrap()), "{other}");
        }
    }

    #[test]
    fn arguments() {
        let parse = |a: &[&str]| parse_args(a.iter().map(|s| s.to_string()));
        let a = parse(&["--setup", "--fullscreen"]).unwrap().unwrap();
        assert!(a.setup);
        assert_eq!(a.fullscreen, Some(true));
        let a = parse(&["--windowed"]).unwrap().unwrap();
        assert_eq!((a.setup, a.fullscreen), (false, Some(false)));
        assert_eq!(parse(&[]).unwrap().unwrap().fullscreen, None);
        assert!(parse(&["--bogus"]).is_err());
    }
}
