use anyhow::Result;
use regex::Regex;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;
use std::sync::LazyLock;

use crate::browser::Session;
use crate::project::{
    ASSETS_DIR, DECK_FILE, Entry, HEADER, NOTES_DIR, NOTES_HEADER, PRESET_DIR, Project, SLIDES_DIR,
    STYLE_FILE, SYSTEM_DIR, decode_entities, extract_notes, html_stems, notes_file, percent_decode,
    shown, slide_meta, slide_sections, validate_name, walk_files, without_comments,
};

#[derive(Debug, Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Debug, Serialize)]
pub struct Issue {
    pub severity: Severity,
    pub code: &'static str,
    pub file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slide: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub message: String,
}

#[derive(Debug, Serialize, Default)]
pub struct Report {
    pub ok: bool,
    pub errors: usize,
    pub warnings: usize,
    pub rendered: bool,
    pub issues: Vec<Issue>,
}

static IMG_SRC_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?is)<img\b[^>]*?\ssrc\s*=\s*["']([^"']*)["']"#).unwrap());

static CLASS_SELECTOR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\.([\p{L}_-][\p{L}\p{N}_-]*)").unwrap());
static EMBEDDED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?is)<style\b[^>]*>.*?</style>|<script\b[^>]*>.*?</script>").unwrap()
});
static TAG_CLASS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<[a-z][^<>]*?\sclass\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap()
});

struct SlideRef<'a> {
    file: &'a str,
    id: String,
}

impl Report {
    fn add(&mut self, severity: Severity, code: &'static str, at: &SlideRef, message: String) {
        self.issues.push(Issue {
            severity,
            code,
            file: at.file.to_string(),
            slide: (!at.id.is_empty()).then(|| at.id.clone()),
            target: None,
            message,
        });
    }

    fn finish(mut self, rendered: bool) -> Self {
        self.rendered = rendered;
        self.errors = self
            .issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .count();
        self.warnings = self.issues.len() - self.errors;
        self.ok = self.errors == 0;
        self
    }
}

pub fn run(project: &Project, render: bool) -> Result<Report> {
    let mut report = Report::default();
    let entries = project.entries()?;
    check_deck(project, &entries, &mut report);
    check_notes(project, &entries, &mut report);
    check_encoding(project, &mut report);
    let classes = defined_classes(project);
    for entry in &entries {
        check_slide(project, entry, &classes, &mut report);
    }
    if render {
        check_rendered(project, &entries, &mut report)?;
    }
    Ok(report.finish(render))
}

fn check_deck(project: &Project, entries: &[Entry], report: &mut Report) {
    let deck = SlideRef {
        file: DECK_FILE,
        id: String::new(),
    };
    if entries.is_empty() {
        report.add(
            Severity::Warning,
            "deck-empty",
            &deck,
            format!("{DECK_FILE} has no slides (-> garrulous add <id>)"),
        );
    }
    let mut seen = HashSet::new();
    let mut listed = HashSet::new();
    for entry in entries {
        let at = SlideRef {
            file: DECK_FILE,
            id: entry.id(),
        };
        if !seen.insert(entry.src.clone()) {
            report.add(
                Severity::Warning,
                "slide-duplicate",
                &at,
                format!("{} appears more than once in {DECK_FILE}", entry.src),
            );
        }
        match project.slide_path(entry).canonicalize() {
            Ok(path) => {
                listed.insert(path);
            }
            Err(_) => report.add(
                Severity::Error,
                "slide-missing",
                &at,
                format!(
                    "{} does not exist (-> if renamed: garrulous rename {id} <new-id>, if deleted: garrulous remove {id})",
                    entry.src,
                    id = entry.id()
                ),
            ),
        }
    }
    let slides_dir = project.path(SLIDES_DIR);
    for name in html_stems(&slides_dir) {
        let path = slides_dir.join(format!("{name}.html"));
        if path.canonicalize().is_ok_and(|p| listed.contains(&p)) {
            continue;
        }
        let file = format!("{SLIDES_DIR}/{name}.html");
        report.add(
            Severity::Warning,
            "slide-orphan",
            &SlideRef {
                file: &file,
                id: String::new(),
            },
            if validate_name("slide id", &name).is_ok() {
                format!("slide file is not in {DECK_FILE} (-> garrulous add {name} [--after <id>] registers it as is)")
            } else {
                format!("slide file is not in {DECK_FILE} (-> rename it using lowercase letters, digits and hyphens, then garrulous add <id>)")
            },
        );
    }
}

fn check_notes(project: &Project, entries: &[Entry], report: &mut Report) {
    for id in html_stems(&project.path(NOTES_DIR)) {
        let file = notes_file(&id);
        let html = std::fs::read_to_string(project.path(&file));
        if html.is_ok_and(|html| html.lines().next().map(str::trim_end) != Some(NOTES_HEADER)) {
            report.add(
                Severity::Error,
                "header-modified",
                &SlideRef {
                    file: &file,
                    id: id.clone(),
                },
                format!("line 1 must be the fixed header: {NOTES_HEADER}"),
            );
        }
        if entries.iter().any(|entry| entry.id() == id) {
            continue;
        }
        report.add(
            Severity::Warning,
            "notes-orphan",
            &SlideRef {
                file: &file,
                id: String::new(),
            },
            format!("no slide in {DECK_FILE} has the id `{id}` (-> rename the file to the id of its slide, or delete it)"),
        );
    }
}

fn check_encoding(project: &Project, report: &mut Report) {
    let files = [SLIDES_DIR, NOTES_DIR, PRESET_DIR, ASSETS_DIR]
        .iter()
        .flat_map(|dir| walk_files(&project.path(dir)))
        .chain([project.path(STYLE_FILE)])
        .filter(|path| {
            path.extension()
                .is_some_and(|x| ["html", "css", "js"].iter().any(|text| x == *text))
        });
    for path in files {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        if std::str::from_utf8(&bytes).is_err() {
            let file = shown(path.strip_prefix(&project.root).unwrap_or(&path));
            report.add(
                Severity::Error,
                "encoding-invalid",
                &SlideRef {
                    file: &file,
                    id: String::new(),
                },
                "not UTF-8 (-> save it as UTF-8)".into(),
            );
        }
    }
}

fn class_selectors(css: &str) -> impl Iterator<Item = String> {
    CLASS_SELECTOR_RE
        .captures_iter(css)
        .map(|c| c[1].to_string())
}

fn defined_classes(project: &Project) -> BTreeSet<String> {
    [SYSTEM_DIR, PRESET_DIR]
        .iter()
        .flat_map(|dir| walk_files(&project.path(dir)))
        .chain([project.path(STYLE_FILE)])
        .filter(|p| p.extension().is_some_and(|x| x == "css"))
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .flat_map(|css| class_selectors(&css).collect::<Vec<_>>())
        .collect()
}

fn markup(html: &str) -> String {
    EMBEDDED_RE
        .replace_all(&without_comments(html), "")
        .into_owned()
}

fn missing_images(html: &str, exists: impl Fn(&str) -> bool) -> Vec<String> {
    IMG_SRC_RE
        .captures_iter(&markup(html))
        .map(|c| c[1].trim().to_string())
        .filter(|src| {
            let local = decode_entities(src);
            let local = local.split(['?', '#']).next().unwrap_or_default();
            !src.is_empty() && !is_remote(src) && !exists(&percent_decode(local))
        })
        .collect()
}

fn undefined_classes(html: &str, defined: &BTreeSet<String>) -> BTreeSet<String> {
    let visible = without_comments(html);
    let local: BTreeSet<String> = EMBEDDED_RE
        .find_iter(&visible)
        .flat_map(|m| class_selectors(m.as_str()).collect::<Vec<_>>())
        .collect();
    TAG_CLASS_RE
        .captures_iter(&markup(html))
        .filter_map(|c| c.get(1).or(c.get(2)))
        .flat_map(|m| m.as_str().split_whitespace())
        .filter(|class| !["slide", "bleed"].contains(class))
        .filter(|class| !class.starts_with("layout-") && !class.starts_with("language-"))
        .filter(|class| !defined.contains(*class) && !local.contains(*class))
        .map(str::to_string)
        .collect()
}

fn check_slide(project: &Project, entry: &Entry, classes: &BTreeSet<String>, report: &mut Report) {
    let path = project.slide_path(entry);
    let Ok(html) = std::fs::read_to_string(&path) else {
        return;
    };
    let at = SlideRef {
        file: &entry.src,
        id: entry.id(),
    };
    if html.lines().next().map(str::trim_end) != Some(HEADER) {
        report.add(
            Severity::Error,
            "header-modified",
            &at,
            format!("line 1 must be the fixed header: {HEADER}"),
        );
    }
    match slide_sections(&markup(&html)).len() {
        1 => {}
        0 => report.add(
            Severity::Error,
            "section-missing",
            &at,
            "missing <section class=\"slide layout-...\">".into(),
        ),
        n => report.add(
            Severity::Error,
            "section-multiple",
            &at,
            format!("found {n} <section class=\"slide\"> elements (one slide per file)"),
        ),
    }
    let available = || {
        classes
            .iter()
            .filter_map(|c| c.strip_prefix("layout-"))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let meta = slide_meta(&html);
    if extract_notes(&html).is_some() {
        report.add(
            Severity::Warning,
            "notes-inline",
            &at,
            format!(
                "<aside class=\"notes\"> is shown on the slide (-> garrulous update moves it to {})",
                notes_file(&entry.id())
            ),
        );
    }
    match meta.layout {
        None => report.add(
            Severity::Warning,
            "layout-missing",
            &at,
            format!("missing layout-* class (available: {})", available()),
        ),
        Some(layout) if !classes.contains(&format!("layout-{layout}")) => report.add(
            Severity::Warning,
            "layout-unknown",
            &at,
            format!(
                "layout-{layout} is not defined in any CSS (available: {})",
                available()
            ),
        ),
        Some(_) => {}
    }
    for class in undefined_classes(&html, classes) {
        report.add(
            Severity::Warning,
            "class-unknown",
            &at,
            format!(
                "class \"{class}\" is not defined in any CSS (-> fix the name, or define it in {STYLE_FILE} or {PRESET_DIR}/{STYLE_FILE})"
            ),
        );
    }
    let dir = path.parent().unwrap_or(Path::new("."));
    for src in missing_images(&html, |local| dir.join(local).is_file()) {
        report.add(
            Severity::Error,
            "image-missing",
            &at,
            format!("image not found: {src}"),
        );
    }
}

fn check_rendered(project: &Project, entries: &[Entry], report: &mut Report) -> Result<()> {
    let targets: Vec<Entry> = entries
        .iter()
        .filter(|e| project.slide_path(e).is_file())
        .cloned()
        .collect();
    if targets.is_empty() {
        return Ok(());
    }
    let session = Session::launch()?;
    session.open_slides(&project.rendered_paths(&targets)?)?;
    let pages = session.eval_json(RENDER_JS)?;
    for (entry, findings) in targets.iter().zip(pages.as_array().into_iter().flatten()) {
        for finding in findings.as_array().into_iter().flatten() {
            if let Some(issue) = rendered_issue(entry, finding)
                && !already_missing(report, &issue, finding)
            {
                report.issues.push(issue);
            }
        }
    }
    Ok(())
}

fn already_missing(report: &Report, issue: &Issue, finding: &Value) -> bool {
    let src = finding["detail"].as_str().unwrap_or("").trim();
    issue.code == "image-broken"
        && report.issues.iter().any(|i| {
            i.code == "image-missing"
                && i.slide == issue.slide
                && i.message.ends_with(&format!(": {src}"))
        })
}

fn rendered_issue(entry: &Entry, finding: &Value) -> Option<Issue> {
    let detail = finding["detail"].as_str().unwrap_or("");
    let excerpt = match finding["text"].as_str() {
        Some(t) if !t.is_empty() => format!(" - \"{t}\""),
        _ => String::new(),
    };
    let (severity, code, message) = match finding["kind"].as_str()? {
        "overflow" => (
            Severity::Error,
            "overflow",
            format!("overflows the slide ({detail}); shorten the text or split the slide{excerpt}"),
        ),
        "clipped" => (
            Severity::Error,
            "clipped",
            format!("content is clipped inside an element ({detail}){excerpt}"),
        ),
        "image-broken" => (
            Severity::Error,
            "image-broken",
            format!("image failed to load: {detail}"),
        ),
        "image-timeout" => (
            Severity::Error,
            "image-broken",
            format!("image did not load within 5 seconds: {detail}"),
        ),
        "structure" => (
            Severity::Error,
            "section-count",
            format!("rendered slide has {detail} section.slide elements (expected exactly 1)"),
        ),
        "font-too-small" => (
            Severity::Warning,
            "font-too-small",
            format!("text is too small ({detail}, minimum 1.25cqw){excerpt}"),
        ),
        "overlap" => (
            Severity::Warning,
            "overlap",
            format!(
                "content overlaps {detail} (-> shorten it, or add class=\"bleed\" if intended){excerpt}"
            ),
        ),
        _ => return None,
    };
    Some(Issue {
        severity,
        code,
        file: entry.src.clone(),
        slide: Some(entry.id()),
        target: finding["target"].as_str().map(str::to_string),
        message,
    })
}

fn is_remote(src: &str) -> bool {
    let s = src.to_ascii_lowercase();
    ["http:", "https:", "data:", "//"]
        .iter()
        .any(|prefix| s.starts_with(prefix))
}

const RENDER_JS: &str = include_str!("../resources/browser/render.js");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_images_are_checked() {
        let html = r#"<!-- <img src="a.png"> --><script>'<img src="b.png">'</script>
            <img data-src="c.png"><img src="my%20image.svg?v=1"><img src="https://example.com/d.png">
            <img alt="" src="e.png">"#;
        assert_eq!(missing_images(html, |s| s == "my image.svg"), ["e.png"]);
    }

    #[test]
    fn sections_in_comments_are_not_counted() {
        let html = r#"<!-- <section class="slide"> --><section class="slide layout-content"><section class="slide-inner">"#;
        assert_eq!(slide_sections(&markup(html)).len(), 1);
    }

    #[test]
    fn locally_defined_classes_are_known() {
        let defined = BTreeSet::from(["card".to_string()]);
        let html = r#"<style>.own { color: red }</style><p class="card own typo"></p>"#;
        assert_eq!(
            undefined_classes(html, &defined),
            BTreeSet::from(["typo".to_string()])
        );
    }
}
