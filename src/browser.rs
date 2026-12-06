use anyhow::{Context, Result, anyhow, bail};
use headless_chrome::protocol::cdp::{Browser as BrowserDomain, Emulation, Page};
use headless_chrome::types::PrintToPdfOptions;
use headless_chrome::{Browser, Tab};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::html;
use crate::project::{file_stem, file_url, shown, write_file};

pub const WIDTH: u32 = 1920;
pub const HEIGHT: u32 = 1080;

#[derive(Clone, Copy)]
pub enum ImageFormat {
    Png,
    Jpeg { quality: u32 },
}

const CANDIDATES: &[&str] = &[
    "google-chrome",
    "google-chrome-stable",
    "chrome",
    "chromium",
    "chromium-browser",
    "microsoft-edge",
    "microsoft-edge-stable",
    "msedge",
];

const MAC_PATHS: &[&str] = &[
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/Applications/Chromium.app/Contents/MacOS/Chromium",
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
];

const WINDOWS_ROOTS: &[&str] = &["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"];
const WINDOWS_PATHS: &[&str] = &[
    r"Google\Chrome\Application\chrome.exe",
    r"Chromium\Application\chrome.exe",
    r"Microsoft\Edge\Application\msedge.exe",
];

pub fn find_chrome() -> Result<PathBuf> {
    if let Some(p) = std::env::var_os("GARRULOUS_CHROME") {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Ok(p);
        }
        bail!("GARRULOUS_CHROME points to a missing file: {}", shown(&p));
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            for name in CANDIDATES {
                let p = dir.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
                if p.is_file() {
                    return Ok(p);
                }
            }
        }
    }
    for p in MAC_PATHS {
        let p = PathBuf::from(p);
        if p.is_file() {
            return Ok(p);
        }
    }
    if cfg!(windows) {
        for path in WINDOWS_PATHS {
            for root in WINDOWS_ROOTS.iter().filter_map(std::env::var_os) {
                let p = PathBuf::from(root).join(path);
                if p.is_file() {
                    return Ok(p);
                }
            }
        }
    }
    bail!(
        "Chromium / Chrome not found.\n  -> set GARRULOUS_CHROME to the browser executable\n  -> for browser-free checks only: garrulous check --static"
    )
}

const CHROME_ARGS: &[&str] = &[
    "--headless",
    "--remote-debugging-port=0",
    "--allow-file-access-from-files",
    "--hide-scrollbars",
    "--force-device-scale-factor=1",
    "--force-color-profile=srgb",
    "--disable-gpu",
    "--disable-dev-shm-usage",
    "--disable-extensions",
    "--disable-sync",
    "--disable-breakpad",
    "--disable-default-apps",
    "--disable-background-networking",
    "--disable-background-timer-throttling",
    "--disable-backgrounding-occluded-windows",
    "--disable-renderer-backgrounding",
    "--disable-hang-monitor",
    "--disable-popup-blocking",
    "--enable-automation",
    "--metrics-recording-only",
    "--no-first-run",
    "--password-store=basic",
    "--use-mock-keychain",
];
const MIN_MAJOR_VERSION: u32 = 125;
const LOG_LINES: usize = 10;
const LAUNCH_TIMEOUT: Duration = Duration::from_secs(20);
const EXIT_TIMEOUT: Duration = Duration::from_secs(3);
const IDLE_TIMEOUT: Duration = Duration::from_secs(300);
const LOAD_TIMEOUT: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(15);
const MARK_PREVIOUS_DOCUMENT_JS: &str = "window.__garrulousPrevious = true";
const FRAMES_READY_JS: &str = include_str!("../resources/browser/frames-ready.js");
const PENDING_FRAMES_JS: &str = include_str!("../resources/browser/pending-frames.js");
const SILENCE_DIALOGS_JS: &str =
    "window.alert = () => {}; window.confirm = () => false; window.prompt = () => null;";
const ASSETS_READY_JS: &str = include_str!("../resources/browser/assets-ready.js");
const PAGE_RECTS_JS: &str = "JSON.stringify([...document.querySelectorAll('iframe.page')].map(f => { const r = f.getBoundingClientRect(); return [r.left + scrollX, r.top + scrollY]; }))";

const SHEET_JS: &str = include_str!("../resources/browser/sheet.js");

static ACTIVE: Mutex<Option<Active>> = Mutex::new(None);

struct Active {
    pid: u32,
    dir: PathBuf,
}

pub fn install_signal_cleanup() {
    let _ = ctrlc::set_handler(|| {
        if let Ok(mut active) = ACTIVE.lock()
            && let Some(active) = active.take()
        {
            terminate(active.pid);
            remove_dir(&active.dir);
        }
        std::process::exit(130);
    });
}

#[cfg(unix)]
fn terminate(pid: u32) {
    unsafe {
        libc::kill(-(pid as libc::pid_t), libc::SIGKILL);
    }
}

#[cfg(not(unix))]
fn terminate(pid: u32) {
    let _ = Command::new("taskkill")
        .args(["/F", "/T", "/PID", &pid.to_string()])
        .output();
}

fn remove_dir(dir: &Path) {
    let deadline = Instant::now() + EXIT_TIMEOUT;
    while std::fs::remove_dir_all(dir).is_err() && dir.exists() && Instant::now() < deadline {
        std::thread::sleep(POLL_INTERVAL);
    }
}

struct Chrome {
    child: Child,
    dir: PathBuf,
    log: Arc<Mutex<Vec<String>>>,
}

impl Drop for Chrome {
    fn drop(&mut self) {
        let deadline = Instant::now() + EXIT_TIMEOUT;
        while matches!(self.child.try_wait(), Ok(None)) && Instant::now() < deadline {
            std::thread::sleep(POLL_INTERVAL);
        }
        terminate(self.child.id());
        let _ = self.child.wait();
        remove_dir(&self.dir);
        if let Ok(mut active) = ACTIVE.lock() {
            *active = None;
        }
    }
}

impl Chrome {
    fn spawn(chrome: &Path) -> Result<Self> {
        let dir = std::env::temp_dir().join(format!(
            "garrulous-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or_default()
        ));
        let mut command = Command::new(chrome);
        command
            .args(CHROME_ARGS)
            .arg(format!("--window-size={WIDTH},{HEIGHT}"))
            .arg(format!("--user-data-dir={}", dir.join("profile").display()))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);

        let mut active = ACTIVE
            .lock()
            .map_err(|_| anyhow!("browser lock poisoned"))?;
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder
            .create(&dir)
            .with_context(|| format!("cannot create directory: {}", shown(&dir)))?;
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                remove_dir(&dir);
                return Err(error)
                    .with_context(|| format!("cannot launch browser: {}", shown(chrome)));
            }
        };
        *active = Some(Active {
            pid: child.id(),
            dir: dir.clone(),
        });
        drop(active);

        let log = Arc::new(Mutex::new(vec![]));
        if let Some(stderr) = child.stderr.take() {
            let log = log.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(stderr).split(b'\n').map_while(Result::ok) {
                    if let Ok(mut log) = log.lock()
                        && log.len() < LOG_LINES
                    {
                        log.push(String::from_utf8_lossy(&line).trim().to_string());
                    }
                }
            });
        }
        Ok(Self { child, dir, log })
    }

    fn debug_url(&mut self, chrome: &Path) -> Result<String> {
        let file = self.dir.join("profile").join("DevToolsActivePort");
        let deadline = Instant::now() + LAUNCH_TIMEOUT;
        let reason = loop {
            if let Ok(text) = std::fs::read_to_string(&file)
                && let Some((port, path)) = text.split_once('\n')
                && !path.is_empty()
            {
                return Ok(format!("ws://127.0.0.1:{port}{}", path.trim()));
            }
            match self.child.try_wait() {
                Ok(Some(status)) if !status.success() => break status.to_string(),
                _ if Instant::now() > deadline => {
                    break format!("not ready within {} seconds", LAUNCH_TIMEOUT.as_secs());
                }
                _ => std::thread::sleep(POLL_INTERVAL),
            }
        };
        std::thread::sleep(POLL_INTERVAL);
        let log = self
            .log
            .lock()
            .map(|log| log.join("\n    "))
            .unwrap_or_default();
        let log = match log.trim() {
            "" => String::new(),
            log => format!("\n    {log}"),
        };
        bail!(
            "cannot launch browser: {} ({reason}){log}\n  -> set GARRULOUS_CHROME to another browser executable\n  -> as root or in a container: set it to a wrapper script that adds --no-sandbox\n  -> for browser-free checks only: garrulous check --static",
            shown(chrome)
        )
    }
}

fn major_version(product: &str) -> Option<u32> {
    product.split_once('/')?.1.split('.').next()?.parse().ok()
}

pub struct Session {
    tab: Arc<Tab>,
    _browser: Browser,
    chrome: Chrome,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.tab.call_method(BrowserDomain::Close(None));
    }
}

impl Session {
    pub fn launch() -> Result<Self> {
        let path = find_chrome()?;
        let mut chrome = Chrome::spawn(&path)?;
        let url = chrome.debug_url(&path)?;
        let browser = Browser::connect_with_timeout(url, IDLE_TIMEOUT)
            .with_context(|| format!("cannot connect to browser: {}", shown(&path)))?;
        let product = browser
            .get_version()
            .context("cannot get browser version")?
            .product;
        if let Some(major) = major_version(&product)
            && major < MIN_MAJOR_VERSION
        {
            bail!(
                "browser is too old: {} ({product}, {MIN_MAJOR_VERSION} or later required)\n  -> update it, or set GARRULOUS_CHROME to another browser executable",
                shown(&path)
            );
        }
        let tab = browser.new_tab().context("cannot open a browser tab")?;
        tab.set_default_timeout(Duration::from_secs(60));
        tab.call_method(Emulation::SetDeviceMetricsOverride {
            width: WIDTH,
            height: HEIGHT,
            device_scale_factor: 1.0,
            mobile: false,
            scale: None,
            screen_width: Some(WIDTH),
            screen_height: Some(HEIGHT),
            position_x: None,
            position_y: None,
            dont_set_visible_size: None,
            screen_orientation: None,
            viewport: None,
            display_feature: None,
            device_posture: None,
        })
        .context("failed to set viewport")?;
        tab.call_method(Page::AddScriptToEvaluateOnNewDocument {
            source: SILENCE_DIALOGS_JS.into(),
            world_name: None,
            include_command_line_api: None,
            run_immediately: None,
        })
        .context("failed to silence dialogs")?;
        Ok(Self {
            tab,
            _browser: browser,
            chrome,
        })
    }

    pub fn open_slides(&self, slides: &[PathBuf]) -> Result<()> {
        let path = self.chrome.dir.join("slides.html");
        write_file(&path, print_document(slides))?;
        let _ = self.tab.evaluate(MARK_PREVIOUS_DOCUMENT_JS, false);
        self.tab
            .navigate_to(&file_url(&path))
            .with_context(|| format!("cannot open page: {}", shown(&path)))?;
        self.wait_until_ready(slides)?;
        self.tab
            .evaluate(ASSETS_READY_JS, true)
            .context("failed while waiting for page load")?;
        Ok(())
    }

    fn wait_until_ready(&self, slides: &[PathBuf]) -> Result<()> {
        let deadline = Instant::now() + LOAD_TIMEOUT;
        while !self.evaluates_true(FRAMES_READY_JS) {
            if Instant::now() > deadline {
                let pending = self.eval_json(PENDING_FRAMES_JS).unwrap_or_default();
                let names: Vec<String> = pending
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|i| file_stem(slides.get(i.as_u64()? as usize)?))
                    .collect();
                bail!(
                    "page load timed out: {}\n  -> look for scripts that navigate away or never finish",
                    names.join(", ")
                );
            }
            std::thread::sleep(POLL_INTERVAL);
        }
        Ok(())
    }

    fn evaluates_true(&self, expr: &str) -> bool {
        self.tab
            .evaluate(expr, false)
            .ok()
            .and_then(|o| o.value)
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
    }

    pub fn eval_json(&self, expr: &str) -> Result<serde_json::Value> {
        let obj = self
            .tab
            .evaluate(expr, true)
            .context("failed to evaluate script")?;
        let s = obj
            .value
            .and_then(|v| v.as_str().map(str::to_string))
            .ok_or_else(|| anyhow!("script did not return a string"))?;
        Ok(serde_json::from_str(&s)?)
    }

    pub fn screenshots(&self, format: ImageFormat) -> Result<Vec<Vec<u8>>> {
        let origins = self.eval_json(PAGE_RECTS_JS)?;
        origins
            .as_array()
            .into_iter()
            .flatten()
            .map(|origin| {
                self.screenshot(
                    origin[0].as_f64().unwrap_or_default(),
                    origin[1].as_f64().unwrap_or_default(),
                    WIDTH as f64,
                    HEIGHT as f64,
                    format,
                )
            })
            .collect()
    }

    fn screenshot(
        &self,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        format: ImageFormat,
    ) -> Result<Vec<u8>> {
        use base64::Engine;
        let data = self
            .tab
            .call_method(Page::CaptureScreenshot {
                format: Some(match format {
                    ImageFormat::Png => Page::CaptureScreenshotFormatOption::Png,
                    ImageFormat::Jpeg { .. } => Page::CaptureScreenshotFormatOption::Jpeg,
                }),
                quality: match format {
                    ImageFormat::Png => None,
                    ImageFormat::Jpeg { quality } => Some(quality),
                },
                clip: Some(Page::Viewport {
                    x,
                    y,
                    width,
                    height,
                    scale: 1.0,
                }),
                from_surface: Some(true),
                capture_beyond_viewport: Some(true),
                optimize_for_speed: None,
            })
            .context("failed to capture screenshot")?
            .data;
        Ok(base64::engine::general_purpose::STANDARD.decode(data)?)
    }

    pub fn sheets(&self, labels: &[String]) -> Result<Vec<Vec<u8>>> {
        let sheets =
            self.eval_json(&format!("({SHEET_JS})({})", serde_json::to_string(labels)?))?;
        sheets
            .as_array()
            .into_iter()
            .flatten()
            .map(|sheet| {
                let side = |i: usize| sheet[i].as_f64().unwrap_or_default();
                self.screenshot(0.0, side(0), side(1), side(2), ImageFormat::Png)
            })
            .collect()
    }

    pub fn pdf(&self) -> Result<Vec<u8>> {
        self.tab
            .print_to_pdf(Some(PrintToPdfOptions {
                print_background: Some(true),
                prefer_css_page_size: Some(true),
                margin_top: Some(0.0),
                margin_bottom: Some(0.0),
                margin_left: Some(0.0),
                margin_right: Some(0.0),
                ..Default::default()
            }))
            .context("failed to generate PDF")
    }
}

fn print_document(slides: &[PathBuf]) -> String {
    let frames: String = slides
        .iter()
        .map(|slide| {
            format!(
                "<iframe class=\"page\" src=\"{}\"></iframe>\n",
                html::escape(&file_url(slide))
            )
        })
        .collect();
    format!(
        "<!doctype html>\n<meta charset=\"utf-8\">\n<style>@page {{ size: {WIDTH}px {HEIGHT}px; margin: 0; }} html, body {{ margin: 0; padding: 0; }} iframe.page {{ display: block; width: {WIDTH}px; height: {HEIGHT}px; border: 0; break-after: page; }}</style>\n<body>\n{frames}</body>\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn major_version_is_read_from_product() {
        assert_eq!(major_version("HeadlessChrome/148.0.7778.5"), Some(148));
        assert_eq!(major_version("Edg/125.0.1.2"), Some(125));
        assert_eq!(major_version("unknown"), None);
    }
}
