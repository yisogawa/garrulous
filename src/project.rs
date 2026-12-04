use anyhow::{Context, Result, anyhow, bail};
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub const HEADER: &str =
    r#"<!doctype html><meta charset="utf-8"><link rel="stylesheet" href="../system/main.css">"#;
pub const NOTES_HEADER: &str =
    r#"<!doctype html><meta charset="utf-8"><link rel="stylesheet" href="../system/notes.css">"#;
pub const DECK_FILE: &str = "deck.html";
pub const SLIDES_DIR: &str = "slides";
pub const NOTES_DIR: &str = "notes";
pub const ASSETS_DIR: &str = "assets";
pub const SYSTEM_DIR: &str = "system";
pub const PRESET_DIR: &str = "preset";
pub const TEMPLATES_DIR: &str = "preset/templates";
pub const STYLE_FILE: &str = "style.css";

const SLIDES_CLOSE: &str = "</main>";

static SLIDES_OPEN_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?is)<main\b[^>]*\bid\s*=\s*["']slides["'][^>]*>"#).unwrap());
static IFRAME_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<iframe\b[^>]*?\bsrc\s*=\s*["']([^"']+)["'][^>]*>\s*</iframe>"#).unwrap()
});
static TITLE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<title\b[^>]*>(.*?)</title>").unwrap());
static SECTION_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?is)<section\b([^>]*)>"#).unwrap());
static CLASS_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?is)(?:^|\s)class\s*=\s*["']([^"']*)["']"#).unwrap());
static HEADING_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<(h1|h2|blockquote)\b[^>]*>(.*?)</(?:h1|h2|blockquote)>"#).unwrap()
});
static COMMENT_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<!--.*?-->").unwrap());
static NOTES_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)\s*<aside\b[^>]*\bclass="notes"[^>]*>(.*?)</aside>"#).unwrap()
});
static BREAK_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)<br\s*/?>|</(?:p|div|li|h[1-6]|ul|ol)>").unwrap());
static LIST_ITEM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?is)<li\b[^>]*>").unwrap());
static TAG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<[^>]*>").unwrap());
static FILE_NAME_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9][A-Za-z0-9._-]*$").unwrap());
static NAME_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z0-9][a-z0-9-]*$").unwrap());

pub struct Project {
    pub root: PathBuf,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub src: String,
    pub start: usize,
    pub end: usize,
}

impl Entry {
    pub fn id(&self) -> String {
        file_stem(Path::new(&self.src)).unwrap_or_else(|| self.src.clone())
    }
}

pub struct SlideMeta {
    pub layout: Option<String>,
    pub title: Option<String>,
}

pub enum Placement<'a> {
    Before(&'a Entry),
    After(&'a Entry),
    End,
}

impl Project {
    pub fn find(start: &Path) -> Result<Self> {
        let start =
            canonical(start).with_context(|| format!("directory not found: {}", shown(start)))?;
        start
            .ancestors()
            .find(|dir| is_deck(&dir.join(DECK_FILE)))
            .map(|dir| Self {
                root: dir.to_path_buf(),
            })
            .ok_or_else(|| {
                anyhow!(
                    "no garrulous project found (no {DECK_FILE} in {} or its parents)\n  -> create one: garrulous init [dir]",
                    shown(&start)
                )
            })
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    pub fn read_deck(&self) -> Result<String> {
        std::fs::read_to_string(self.path(DECK_FILE))
            .with_context(|| format!("cannot read {DECK_FILE}"))
    }

    pub fn entries(&self) -> Result<Vec<Entry>> {
        parse_entries(&self.read_deck()?)
    }

    pub fn insert_entry(&self, id: &str, after: Option<&Entry>) -> Result<()> {
        let mut deck = self.read_deck()?;
        insert_iframe(&mut deck, id, after)?;
        self.write_deck(deck)
    }

    pub fn write_deck(&self, deck: impl AsRef<[u8]>) -> Result<()> {
        let path = self.path(DECK_FILE);
        replace_file(&path, deck.as_ref())
            .with_context(|| format!("cannot write: {}", shown(&path)))
    }

    pub fn lock(&self) -> Result<Lock> {
        lock(&self.root).with_context(|| format!("cannot lock: {}", shown(&self.root)))
    }

    pub fn slide_path(&self, entry: &Entry) -> PathBuf {
        self.root.join(&entry.src)
    }

    pub fn notes(&self, id: &str) -> Result<Option<String>> {
        let path = self.path(&notes_file(id));
        if !path.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("cannot read: {}", shown(&path)))?;
        Ok(Some(notes_markdown(&without_comments(&text))).filter(|text| !text.is_empty()))
    }

    pub fn template_path(&self, name: &str) -> PathBuf {
        self.path(TEMPLATES_DIR).join(format!("{name}.html"))
    }

    pub fn template_names(&self) -> Vec<String> {
        html_stems(&self.path(TEMPLATES_DIR))
    }

    pub fn rendered_paths(&self, entries: &[Entry]) -> Result<Vec<PathBuf>> {
        entries
            .iter()
            .map(|entry| {
                self.slide_path(entry).canonicalize().map_err(|_| {
                    anyhow!("{} does not exist (-> garrulous check --static)", entry.src)
                })
            })
            .collect()
    }
}

#[derive(Debug)]
pub struct UsageError(String);

impl std::fmt::Display for UsageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UsageError {}

pub fn usage(message: impl Into<String>) -> anyhow::Error {
    UsageError(message.into()).into()
}

pub fn resolve<'a>(entries: &'a [Entry], key: &str) -> Result<(usize, &'a Entry)> {
    if let Some(found) = entries.iter().enumerate().find(|(_, e)| e.id() == key) {
        return Ok(found);
    }
    match key.parse::<usize>() {
        Ok(n) if (1..=entries.len()).contains(&n) => Ok((n - 1, &entries[n - 1])),
        _ => Err(usage(format!(
            "slide `{key}` is not in {DECK_FILE}\n  -> list: garrulous list"
        ))),
    }
}

fn is_deck(path: &Path) -> bool {
    std::fs::read_to_string(path)
        .map(|s| SLIDES_OPEN_RE.is_match(&without_comments(&s)))
        .unwrap_or(false)
}

pub fn without_comments(html: &str) -> String {
    COMMENT_RE
        .replace_all(html, |c: &regex::Captures| {
            c[0].chars()
                .map(|ch| {
                    if ch == '\n' {
                        "\n".to_string()
                    } else {
                        " ".repeat(ch.len_utf8())
                    }
                })
                .collect::<String>()
        })
        .into_owned()
}

fn slides_region(deck: &str) -> Result<(usize, usize)> {
    let deck = &without_comments(deck);
    let open = SLIDES_OPEN_RE
        .find(deck)
        .ok_or_else(|| anyhow!("{DECK_FILE} has no <main id=\"slides\">"))?;
    let close = deck[open.end()..]
        .find(SLIDES_CLOSE)
        .ok_or_else(|| anyhow!("<main id=\"slides\"> in {DECK_FILE} is not closed"))?;
    Ok((open.end(), open.end() + close))
}

pub fn transplant_slides(deck: &str, skeleton: &str) -> Result<String> {
    let (start, end) = slides_region(deck)?;
    let title = TITLE_RE
        .captures(&without_comments(deck))
        .map(|c| c[1].to_string())
        .unwrap_or_default();
    let mut fresh = skeleton.replace("{{title}}", &title);
    let (fresh_start, fresh_end) = slides_region(&fresh)?;
    fresh.replace_range(fresh_start..fresh_end, &deck[start..end]);
    Ok(fresh)
}

pub fn parse_entries(deck: &str) -> Result<Vec<Entry>> {
    let (start, end) = slides_region(deck)?;
    let visible = without_comments(deck);
    Ok(IFRAME_RE
        .captures_iter(&visible[start..end])
        .map(|c| {
            let whole = c.get(0).unwrap();
            Entry {
                src: c[1].to_string(),
                start: start + whole.start(),
                end: start + whole.end(),
            }
        })
        .collect())
}

pub fn remove_entry(deck: &mut String, entry: &Entry) -> String {
    let tag = deck[entry.start..entry.end].to_string();
    let line_start = deck[..entry.start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = deck[entry.end..]
        .find('\n')
        .map_or(deck.len(), |i| entry.end + i + 1);
    let alone = deck[line_start..entry.start].trim().is_empty()
        && deck[entry.end..line_end].trim().is_empty();
    if alone {
        deck.replace_range(line_start..line_end, "");
    } else {
        deck.replace_range(entry.start..entry.end, "");
    }
    tag
}

pub fn place_entry(deck: &mut String, tag: &str, placement: Placement) -> Result<()> {
    match placement {
        Placement::Before(target) => {
            let line_start = deck[..target.start].rfind('\n').map_or(0, |i| i + 1);
            let indent = &deck[line_start..target.start];
            if indent.trim().is_empty() {
                let text = format!("{indent}{tag}\n");
                deck.insert_str(line_start, &text);
            } else {
                deck.insert_str(target.start, tag);
            }
        }
        Placement::After(target) => {
            let line_start = deck[..target.start].rfind('\n').map_or(0, |i| i + 1);
            let indent = &deck[line_start..target.start];
            let indent = if indent.trim().is_empty() { indent } else { "" };
            let text = format!("\n{indent}{tag}");
            let rest = deck[target.end..].lines().next().unwrap_or_default();
            let at = if without_comments(rest).trim().is_empty() {
                target.end + rest.len()
            } else {
                target.end
            };
            deck.insert_str(at, &text);
        }
        Placement::End => insert_line(deck, tag)?,
    }
    Ok(())
}

fn insert_line(deck: &mut String, line: &str) -> Result<()> {
    let (_, close) = slides_region(deck)?;
    let line_start = deck[..close].rfind('\n').map_or(close, |i| i + 1);
    let at = if deck[line_start..close].trim().is_empty() {
        line_start
    } else {
        close
    };
    deck.insert_str(at, &format!("{line}\n"));
    Ok(())
}

pub fn insert_iframe(deck: &mut String, id: &str, after: Option<&Entry>) -> Result<()> {
    let line = iframe_line(id);
    place_entry(deck, &line, after.map_or(Placement::End, Placement::After))
}

pub fn rename_entries(deck: &mut String, src: &str, id: &str) -> Result<()> {
    for entry in parse_entries(deck)?.iter().rev().filter(|e| e.src == src) {
        let tag = deck[entry.start..entry.end]
            .replacen(src, &format!("{SLIDES_DIR}/{id}.html"), 1)
            .replace(
                &format!("title=\"{}\"", entry.id()),
                &format!("title=\"{id}\""),
            );
        deck.replace_range(entry.start..entry.end, &tag);
    }
    Ok(())
}

fn iframe_line(id: &str) -> String {
    format!(r#"<iframe src="{SLIDES_DIR}/{id}.html" title="{id}" loading="lazy"></iframe>"#)
}

pub fn validate_name(kind: &str, name: &str) -> Result<()> {
    if NAME_RE.is_match(name) {
        return Ok(());
    }
    Err(usage(format!(
        "invalid {kind} `{name}`: use lowercase letters, digits and hyphens, starting with a letter or digit (e.g. intro, q3-results)"
    )))
}

pub fn validate_file_name(kind: &str, name: &str) -> Result<()> {
    if FILE_NAME_RE.is_match(name) {
        return Ok(());
    }
    Err(usage(format!(
        "invalid {kind} `{name}`: use letters, digits, dots, underscores and hyphens, starting with a letter or digit"
    )))
}

pub fn slide_meta(html: &str) -> SlideMeta {
    let visible = without_comments(html);
    let layout = slide_sections(&visible).first().map(|classes| {
        classes
            .iter()
            .find_map(|w| w.strip_prefix("layout-"))
            .unwrap_or_default()
            .to_string()
    });
    let title = HEADING_RE.captures(&visible).map(|c| text_of(&c[2]));
    SlideMeta {
        layout: layout.filter(|l| !l.is_empty()),
        title: title.filter(|t| !t.is_empty()),
    }
}

pub fn extract_notes(html: &str) -> Option<(String, String)> {
    let notes = match NOTES_RE.captures(html)?[1].trim() {
        "" => String::new(),
        notes => format!("{NOTES_HEADER}\n{notes}\n"),
    };
    Some((NOTES_RE.replace(html, "").into_owned(), notes))
}

pub fn slide_sections(html: &str) -> Vec<Vec<String>> {
    SECTION_RE
        .captures_iter(html)
        .filter_map(|c| CLASS_RE.captures(c.get(1)?.as_str()))
        .map(|c| c[1].split_whitespace().map(str::to_string).collect())
        .filter(|classes: &Vec<String>| classes.iter().any(|class| class == "slide"))
        .collect()
}

fn notes_markdown(html: &str) -> String {
    let text = LIST_ITEM_RE.replace_all(html, "- ");
    let text = BREAK_RE.replace_all(&text, "\n");
    let text = decode_entities(&TAG_RE.replace_all(&text, ""));
    let lines: Vec<String> = text
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect();
    lines
        .split(|line| line.is_empty())
        .filter(|block| !block.is_empty())
        .map(|block| block.join("\n"))
        .collect::<Vec<_>>()
        .join("\n\n")
}

pub fn decode_entities(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
}

fn text_of(html: &str) -> String {
    decode_entities(&TAG_RE.replace_all(html, " "))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn shown(path: &Path) -> String {
    let text = path.to_string_lossy();
    match cfg!(windows) {
        true => text.replace('\\', "/"),
        false => text.into_owned(),
    }
}

pub fn canonical(path: &Path) -> std::io::Result<PathBuf> {
    let path = path.canonicalize()?;
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\") {
        Some(plain) if cfg!(windows) && !plain.starts_with("UNC") => Ok(PathBuf::from(plain)),
        _ => Ok(path),
    }
}

pub fn file_url(path: &Path) -> String {
    let path = path.to_string_lossy();
    let path = if cfg!(windows) {
        let path = path.replace('\\', "/");
        match path.strip_prefix("//?/UNC/") {
            Some(share) => format!("//{share}"),
            None => format!("/{}", path.trim_start_matches("//?/")),
        }
    } else {
        path.into_owned()
    };
    let encoded: String = path
        .chars()
        .map(|c| match c {
            ' ' => "%20".to_string(),
            '#' => "%23".to_string(),
            '?' => "%3F".to_string(),
            '%' => "%25".to_string(),
            _ => c.to_string(),
        })
        .collect();
    match encoded.starts_with("//") {
        true => format!("file:{encoded}"),
        false => format!("file://{encoded}"),
    }
}

pub fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let escaped = text
            .get(i + 1..i + 3)
            .filter(|hex| bytes[i] == b'%' && hex.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        decoded.push(escaped.unwrap_or(bytes[i]));
        i += if escaped.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&decoded).into_owned()
}

pub fn create_dir(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("cannot create directory: {}", shown(dir)))
}

pub fn write_file(path: &Path, contents: impl AsRef<[u8]>) -> Result<()> {
    if let Some(parent) = path.parent() {
        create_dir(parent)?;
    }
    if path.is_dir() {
        bail!("cannot write: {} is a directory", shown(path));
    }
    std::fs::write(path, contents).with_context(|| format!("cannot write: {}", shown(path)))
}

fn replace_file(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let target = path.canonicalize()?;
    std::fs::OpenOptions::new().write(true).open(&target)?;
    let permissions = std::fs::metadata(&target)?.permissions();
    let temp = target.with_file_name(format!(".{DECK_FILE}.{}.tmp", std::process::id()));
    let result = std::fs::write(&temp, contents)
        .and_then(|()| std::fs::set_permissions(&temp, permissions))
        .and_then(|()| rename_over(&temp, &target));
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

#[cfg(unix)]
fn rename_over(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::rename(from, to)
}

#[cfg(windows)]
fn rename_over(from: &Path, to: &Path) -> std::io::Result<()> {
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    loop {
        match std::fs::rename(from, to) {
            Err(error)
                if matches!(
                    error.raw_os_error(),
                    Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION)
                ) && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            result => return result,
        }
    }
}

pub fn remove_file(path: &Path) -> Result<()> {
    std::fs::remove_file(path).with_context(|| format!("cannot remove: {}", shown(path)))
}

pub fn refuse_links(root: &Path, rel: &Path) -> Result<()> {
    let mut path = root.to_path_buf();
    for part in rel.components() {
        path.push(part);
        if path.is_symlink() {
            bail!(
                "{} is a symbolic link; refusing to change what it points to\n  -> replace it with a regular file or directory",
                shown(&path)
            );
        }
    }
    Ok(())
}

pub struct Lock(#[allow(dead_code)] std::fs::File);

#[cfg(unix)]
fn lock(root: &Path) -> std::io::Result<Lock> {
    use std::os::fd::AsRawFd;
    let file = std::fs::File::open(root)?;
    while unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
        let error = std::io::Error::last_os_error();
        if error.kind() != std::io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
    Ok(Lock(file))
}

#[cfg(windows)]
fn lock(root: &Path) -> std::io::Result<Lock> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    use std::os::windows::fs::OpenOptionsExt;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let mut hasher = DefaultHasher::new();
    root.hash(&mut hasher);
    let path = std::env::temp_dir().join(format!("garrulous-{:x}.lock", hasher.finish()));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    loop {
        match std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .share_mode(0)
            .open(&path)
        {
            Ok(file) => return Ok(Lock(file)),
            Err(error)
                if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION)
                    && std::time::Instant::now() < deadline =>
            {
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            Err(error) => return Err(error),
        }
    }
}

pub fn file_stem(path: &Path) -> Option<String> {
    path.file_stem().map(|s| s.to_string_lossy().into_owned())
}

fn stems_with_extension(dir: &Path, extension: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == extension))
        .filter_map(|p| file_stem(&p))
        .filter(|name| !name.starts_with('.'))
        .collect();
    names.sort();
    names
}

pub fn notes_file(id: &str) -> String {
    format!("{NOTES_DIR}/{id}.html")
}

pub fn html_stems(dir: &Path) -> Vec<String> {
    stems_with_extension(dir, "html")
}

pub fn walk_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = vec![];
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            files.extend(walk_files(&path));
        } else if path.is_file() && !(kind.is_symlink() && path.is_dir()) {
            files.push(path);
        }
    }
    files.sort();
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    const DECK: &str = "<title>T &amp; U</title>\n<main id=\"slides\">\n  <iframe src=\"slides/a.html\"></iframe>\n  <!-- <iframe src=\"slides/x.html\"></iframe> -->\n  <iframe src=\"slides/b.html\"></iframe> <!-- memo -->\n</main>\n";

    fn ids(deck: &str) -> Vec<String> {
        parse_entries(deck).unwrap().iter().map(Entry::id).collect()
    }

    #[test]
    fn commented_entries_are_ignored() {
        assert_eq!(ids(DECK), ["a", "b"]);
    }

    #[test]
    fn insert_appends_or_follows() {
        let mut deck = DECK.to_string();
        insert_iframe(&mut deck, "c", None).unwrap();
        assert_eq!(ids(&deck), ["a", "b", "c"]);
        let after = parse_entries(&deck).unwrap().remove(0);
        insert_iframe(&mut deck, "d", Some(&after)).unwrap();
        assert_eq!(ids(&deck), ["a", "d", "b", "c"]);
    }

    #[test]
    fn remove_and_place_restore_the_deck() {
        let mut deck = DECK.to_string();
        let first = parse_entries(&deck).unwrap().remove(0);
        let tag = remove_entry(&mut deck, &first);
        assert_eq!(ids(&deck), ["b"]);
        let next = parse_entries(&deck).unwrap().remove(0);
        place_entry(&mut deck, &tag, Placement::Before(&next)).unwrap();
        assert_eq!(ids(&deck), ["a", "b"]);
    }

    #[test]
    fn place_handles_entries_sharing_a_line() {
        let mut deck = "<main id=\"slides\"><iframe src=\"a.html\"></iframe><iframe src=\"b.html\"></iframe></main>".to_string();
        let first = parse_entries(&deck).unwrap().remove(0);
        insert_iframe(&mut deck, "c", Some(&first)).unwrap();
        assert_eq!(ids(&deck), ["a", "c", "b"]);
    }

    #[test]
    fn rename_keeps_position_and_custom_title() {
        let mut deck = DECK.replace(
            "<iframe src=\"slides/b.html\">",
            "<iframe src=\"slides/b.html\" title=\"Own\">",
        );
        insert_iframe(&mut deck, "c", None).unwrap();
        rename_entries(&mut deck, "slides/b.html", "z").unwrap();
        rename_entries(&mut deck, "slides/c.html", "y").unwrap();
        assert_eq!(ids(&deck), ["a", "z", "y"]);
        assert!(deck.contains("<iframe src=\"slides/z.html\" title=\"Own\">"));
        assert!(deck.contains(&iframe_line("y")));
    }

    #[test]
    fn transplant_keeps_title_and_slides() {
        let skeleton = "<title>{{title}}</title><p>new</p><main id=\"slides\"></main>";
        let deck = transplant_slides(DECK, skeleton).unwrap();
        assert!(deck.contains("<title>T &amp; U</title><p>new</p>"));
        assert!(deck.contains("slides/x.html"));
        assert_eq!(ids(&deck), ["a", "b"]);
    }

    #[test]
    fn unclosed_deck_is_an_error() {
        assert!(parse_entries("<main id=\"slides\">").is_err());
    }

    #[test]
    fn resolve_prefers_ids_over_numbers() {
        let entries = parse_entries("<main id=\"slides\"><iframe src=\"2.html\"></iframe><iframe src=\"b.html\"></iframe></main>").unwrap();
        assert_eq!(resolve(&entries, "2").unwrap().0, 0);
        assert_eq!(resolve(&entries, "1").unwrap().0, 0);
        assert!(resolve(&entries, "3").is_err());
    }

    #[test]
    fn meta_ignores_comments() {
        let meta = slide_meta(
            "<!-- <section class=\"slide layout-old\"><h1>Old</h1> --><section class=\"slide layout-new\"><h1>A <b>B</b></h1></section>",
        );
        assert_eq!(meta.layout.as_deref(), Some("new"));
        assert_eq!(meta.title.as_deref(), Some("A B"));
    }

    #[test]
    fn notes_are_extracted() {
        let (rest, notes) = extract_notes(
            "<aside>Kept</aside>\r\n  <aside class=\"notes\" id=\"notes\">\r\n    <p>One</p>\r\n\r\n    <p>a &lt; <b>b</b></p>\r\n  </aside>\r\n</section>\r\n",
        )
        .unwrap();
        assert_eq!(rest, "<aside>Kept</aside>\r\n</section>\r\n");
        assert_eq!(
            notes,
            format!("{NOTES_HEADER}\n<p>One</p>\r\n\r\n    <p>a &lt; <b>b</b></p>\n")
        );
        assert_eq!(extract_notes(&rest), None);
    }

    #[test]
    fn sections_match_whole_class_names() {
        let html = "<section class=\"slide-inner\"><section data-class=\"slide\"><section class='a slide'>";
        assert_eq!(slide_sections(html), [["a", "slide"]]);
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("a%20b"), "a b");
        assert_eq!(percent_decode("%E5%9B%B3.png"), "\u{56f3}.png");
        assert_eq!(percent_decode("\u{56f3}100%"), "\u{56f3}100%");
        assert_eq!(percent_decode("%zz%+1"), "%zz%+1");
    }

    #[test]
    fn names_are_validated() {
        assert!(validate_name("id", "q3-results").is_ok());
        for bad in ["", "../x", "A", "-a", "a/b"] {
            assert!(validate_name("id", bad).is_err());
        }
        for bad in ["", "..", ".git", "a/b", "a\\b"] {
            assert!(validate_file_name("name", bad).is_err());
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_are_refused() {
        let dir = std::env::temp_dir().join(format!("garrulous-links-{}", std::process::id()));
        create_dir(&dir.join("real")).unwrap();
        std::os::unix::fs::symlink("real", dir.join("link")).unwrap();
        let real = refuse_links(&dir, Path::new("real/file"));
        let link = refuse_links(&dir, Path::new("link/file"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(real.is_ok());
        assert!(link.is_err());
    }
}
