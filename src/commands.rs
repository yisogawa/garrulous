use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

use crate::browser::{self, ImageFormat, Session};
use crate::check::{self, Severity};
use crate::html;
use crate::preset::{self, Origin};
use crate::project::{
    self, ASSETS_DIR, DECK_FILE, Entry, NOTES_DIR, PRESET_DIR, Placement, Project, SLIDES_DIR,
    SYSTEM_DIR, TEMPLATES_DIR, create_dir, extract_notes, html_stems, insert_iframe, notes_file,
    refuse_links, remove_file, shown, slide_meta, usage, validate_file_name, validate_name,
    write_file,
};
use crate::skeleton::{self, FileSet};

pub struct Output {
    pub human: String,
    pub json: Value,
    pub exit: i32,
}

impl Output {
    fn ok(human: impl Into<String>, json: Value) -> Self {
        Self {
            human: human.into(),
            json,
            exit: 0,
        }
    }
}

pub fn docs() -> Result<Output> {
    let text = skeleton::agents_md();
    Ok(Output::ok(
        text.trim_end(),
        json!({ "ok": true, "markdown": text }),
    ))
}

pub fn init(dir: &Path, title: Option<String>, preset_name: &str) -> Result<Output> {
    let preset = preset::load(preset_name)?;
    create_dir(dir)?;
    let root = project::canonical(dir)?;
    let title = title
        .or_else(|| Some(root.file_name()?.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "Untitled".into());

    let mut files = skeleton::files();
    files.insert("AGENTS.md".into(), skeleton::agents_md().into_bytes());
    files.retain(|rel, _| !rel.starts_with(PRESET_DIR));
    for (rel, contents) in &preset.files {
        files.insert(Path::new(PRESET_DIR).join(rel), contents.clone());
    }

    let mut deck = text_of(&files, DECK_FILE)?.replace("{{title}}", &html::escape(&title));
    if let Some(title_template) = preset.files.get(Path::new("templates/title.html")) {
        files.insert(
            format!("{SLIDES_DIR}/title.html").into(),
            title_template.clone(),
        );
        insert_iframe(&mut deck, "title", None)?;
    }
    files.insert(DECK_FILE.into(), deck.into_bytes());

    let gitignore = root.join(".gitignore");
    let ignored = match gitignore.exists() {
        true => {
            files.remove(Path::new(".gitignore"));
            let current = std::fs::read_to_string(&gitignore)
                .with_context(|| format!("cannot read: {}", shown(&gitignore)))?;
            with_ignored(&current, "dist/")
        }
        false => None,
    };

    let conflicts: Vec<String> = files
        .keys()
        .filter(|p| root.join(p).exists())
        .map(|p| shown(p))
        .collect();
    if !conflicts.is_empty() {
        bail!(
            "init aborted: existing files would be overwritten: {}\n  -> use an empty directory",
            conflicts.join(", ")
        );
    }
    for (rel, contents) in &files {
        write_file(&root.join(rel), contents)?;
    }
    for dir in [SLIDES_DIR, NOTES_DIR, ASSETS_DIR] {
        create_dir(&root.join(dir))?;
    }
    if let Some(contents) = ignored {
        write_file(&gitignore, contents)?;
    }

    let written = shown_all(files.keys());
    let guide = root.join("AGENTS.md");
    Ok(Output::ok(
        format!(
            "initialized: {}\n  preset: {}\n  guide: read {} first\n  next: garrulous -C {} add <id> --template content\n  preview: open deck.html in a browser",
            shown(&root),
            describe(&preset),
            shown(&guide),
            shown(&root)
        ),
        json!({
            "ok": true,
            "root": shown(&root),
            "preset": preset.name,
            "preset_origin": preset.origin,
            "title": title,
            "guide": shown(&guide),
            "files": written,
        }),
    ))
}

pub fn update(project: &Project, dry_run: bool) -> Result<Output> {
    let _lock = project.lock()?;
    let files = skeleton::files();
    let deck = project.read_deck()?;
    let mut owned = FileSet::new();
    owned.insert("AGENTS.md".into(), skeleton::agents_md().into_bytes());
    owned.insert(
        DECK_FILE.into(),
        project::transplant_slides(&deck, &text_of(&files, DECK_FILE)?)?.into_bytes(),
    );
    owned.extend(
        files
            .into_iter()
            .filter(|(rel, _)| rel.starts_with(SYSTEM_DIR)),
    );

    let mut existing = vec![];
    for (dir, name) in [SLIDES_DIR, TEMPLATES_DIR].into_iter().flat_map(|dir| {
        html_stems(&project.path(dir))
            .into_iter()
            .map(move |name| (dir, name))
    }) {
        let rel = format!("{dir}/{name}.html");
        let html = std::fs::read_to_string(project.path(&rel))
            .with_context(|| format!("cannot read: {rel}"))?;
        let Some((rest, notes)) = extract_notes(&html) else {
            continue;
        };
        owned.insert(rel.into(), rest.into_bytes());
        if dir == SLIDES_DIR && !notes.is_empty() {
            let file = notes_file(&name);
            if project.path(&file).exists() {
                existing.push(file.clone());
            }
            owned.insert(file.into(), notes.into_bytes());
        }
    }
    if !existing.is_empty() {
        bail!(
            "update aborted: speaker notes are both in the slide and in {}\n  -> merge them into the notes file and delete <aside class=\"notes\"> from the slide",
            existing.join(", ")
        );
    }

    for rel in owned.keys() {
        refuse_links(&project.root, rel)?;
    }
    let changed: Vec<&PathBuf> = owned
        .iter()
        .filter(|(rel, contents)| {
            std::fs::read(project.root.join(rel)).ok().as_ref() != Some(*contents)
        })
        .map(|(rel, _)| rel)
        .collect();
    let removed: Vec<PathBuf> = project::walk_files(&project.path(SYSTEM_DIR))
        .into_iter()
        .filter_map(|path| path.strip_prefix(&project.root).ok().map(Path::to_path_buf))
        .filter(|rel| !owned.contains_key(rel))
        .collect();
    if !dry_run {
        for rel in &removed {
            remove_file(&project.root.join(rel))?;
        }
        for (rel, contents) in &owned {
            let path = project.root.join(rel);
            if rel == Path::new(DECK_FILE) {
                if changed.contains(&rel) {
                    project.write_deck(contents)?;
                }
            } else if changed.contains(&rel) || !path.exists() {
                write_file(&path, contents)?;
            }
        }
    }

    let verb = |verb: &'static str, dry: &'static str| if dry_run { dry } else { verb };
    let mut lines: Vec<String> = changed
        .iter()
        .map(|rel| format!("{}: {}", verb("updated", "would update"), shown(rel)))
        .collect();
    lines.extend(
        removed
            .iter()
            .map(|rel| format!("{}: {}", verb("removed", "would remove"), shown(rel))),
    );
    if lines.is_empty() {
        lines.push("already up to date".into());
    } else if !dry_run {
        lines.push("next: garrulous check".into());
    }
    Ok(Output::ok(
        lines.join("\n"),
        json!({ "ok": true, "dry_run": dry_run, "updated": shown_all(changed), "removed": shown_all(&removed) }),
    ))
}

fn shown_all<'a>(paths: impl IntoIterator<Item = &'a PathBuf>) -> Vec<String> {
    paths.into_iter().map(|path| shown(path)).collect()
}

fn describe(preset: &preset::Preset) -> String {
    let origin = match preset.origin {
        Origin::Builtin => "built-in",
        Origin::User => "~/.garrulous",
    };
    format!("{} ({origin})", preset.name)
}

fn text_of(files: &FileSet, rel: &str) -> Result<String> {
    files
        .get(Path::new(rel))
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .with_context(|| format!("skeleton is missing {rel}"))
}

fn with_ignored(current: &str, pattern: &str) -> Option<String> {
    let bare = pattern.trim_matches('/');
    if current.lines().any(|l| l.trim().trim_matches('/') == bare) {
        return None;
    }
    let newline = match current.is_empty() || current.ends_with('\n') {
        true => "",
        false => "\n",
    };
    Some(format!("{current}{newline}{pattern}\n"))
}

const DEFAULT_TEMPLATE: &str = "content";

pub fn add(
    project: &Project,
    id: &str,
    template: Option<&str>,
    after: Option<String>,
) -> Result<Output> {
    validate_name("slide id", id)?;
    let _lock = project.lock()?;
    let file = format!("{SLIDES_DIR}/{id}.html");
    let path = project.path(&file);
    let entries = project.entries()?;
    if entries.iter().any(|e| e.id() == id) {
        return Err(usage(format!(
            "id `{id}` is already in {DECK_FILE}; choose another id"
        )));
    }
    let (index, after_entry) = match after.as_deref() {
        Some(key) => {
            let (i, entry) = project::resolve(&entries, key)?;
            (i + 1, Some(entry))
        }
        None => (entries.len(), None),
    };
    if path.exists() {
        return register(project, id, &file, template, index, after_entry);
    }
    let template = template.unwrap_or(DEFAULT_TEMPLATE);
    validate_file_name("template name", template)?;
    let Ok(html) = std::fs::read_to_string(project.template_path(template)) else {
        return Err(usage(format!(
            "template `{template}` not found in {TEMPLATES_DIR}/ (available: {})",
            project.template_names().join(", ")
        )));
    };
    write_file(&path, &html)?;
    if let Err(error) = project.insert_entry(id, after_entry) {
        remove_file(&path)?;
        return Err(error);
    }
    let layout = slide_meta(&html).layout;
    Ok(Output::ok(
        format!("added: {file} (slide {}, template {template})", index + 1),
        json!({ "ok": true, "id": id, "file": file, "index": index + 1, "template": template, "layout": layout }),
    ))
}

fn register(
    project: &Project,
    id: &str,
    file: &str,
    template: Option<&str>,
    index: usize,
    after: Option<&Entry>,
) -> Result<Output> {
    if template.is_some() {
        return Err(usage(format!(
            "{file} already exists\n  -> choose another id, or omit --template to register the file as is"
        )));
    }
    let path = project.path(file);
    let html =
        std::fs::read_to_string(&path).with_context(|| format!("cannot read: {}", shown(&path)))?;
    project.insert_entry(id, after)?;
    let layout = slide_meta(&html).layout;
    Ok(Output::ok(
        format!("registered existing file: {file} (slide {})", index + 1),
        json!({ "ok": true, "id": id, "file": file, "index": index + 1, "template": null, "layout": layout }),
    ))
}

pub fn list(project: &Project) -> Result<Output> {
    let entries = project.entries()?;
    let mut human = String::new();
    let mut rows = vec![];
    for (i, entry) in entries.iter().enumerate() {
        let html = std::fs::read_to_string(project.slide_path(entry)).ok();
        let meta = html.as_deref().map(slide_meta);
        let layout = meta.as_ref().and_then(|m| m.layout.clone());
        let title = meta.as_ref().and_then(|m| m.title.clone());
        let notes = project.notes(&entry.id())?.is_some();
        human.push_str(&format!(
            "{:>3}  {:<20} {:<11} {}{}\n",
            i + 1,
            entry.id(),
            layout.as_deref().unwrap_or("-"),
            title.as_deref().unwrap_or(""),
            if html.is_some() {
                ""
            } else {
                "  [missing file]"
            }
        ));
        rows.push(json!({
            "index": i + 1,
            "id": entry.id(),
            "file": entry.src,
            "exists": html.is_some(),
            "layout": layout,
            "title": title,
            "notes": notes,
        }));
    }
    if entries.is_empty() {
        human.push_str("no slides yet (-> garrulous add <id>)");
    }
    Ok(Output::ok(
        human.trim_end(),
        json!({ "ok": true, "slides": rows }),
    ))
}

pub enum Target {
    Position(usize),
    After(String),
    Before(String),
}

pub fn move_slide(project: &Project, id: &str, target: Target) -> Result<Output> {
    let _lock = project.lock()?;
    let mut deck = project.read_deck()?;
    let entries = project::parse_entries(&deck)?;
    let (from, moving) = project::resolve(&entries, id)?;
    let moving_id = moving.id();
    let anchor = match &target {
        Target::After(key) | Target::Before(key) => {
            let (_, entry) = project::resolve(&entries, key)?;
            if entry.id() == moving_id {
                return Err(usage(format!(
                    "cannot move `{moving_id}` relative to itself"
                )));
            }
            Some(entry.id())
        }
        Target::Position(n) if !(1..=entries.len()).contains(n) => {
            return Err(usage(format!(
                "position {n} is out of range (1..={})",
                entries.len()
            )));
        }
        Target::Position(_) => None,
    };
    let tag = project::remove_entry(&mut deck, moving);
    let rest = project::parse_entries(&deck)?;
    let find = |key: &str| rest.iter().find(|e| e.id() == key);
    let placement = match (&target, anchor.as_deref()) {
        (Target::After(_), Some(key)) => find(key).map(Placement::After),
        (Target::Before(_), Some(key)) => find(key).map(Placement::Before),
        (Target::Position(n), _) => Some(match rest.get(n - 1) {
            Some(entry) => Placement::Before(entry),
            None => Placement::End,
        }),
        _ => None,
    }
    .context("slide order changed while moving")?;
    project::place_entry(&mut deck, &tag, placement)?;
    let to = project::parse_entries(&deck)?
        .iter()
        .position(|e| e.id() == moving_id)
        .map_or(0, |i| i + 1);
    project.write_deck(deck)?;
    Ok(Output::ok(
        format!("moved {moving_id}: {} -> {to}", from + 1),
        json!({ "ok": true, "id": moving_id, "from": from + 1, "to": to }),
    ))
}

pub fn rename_slide(project: &Project, id: &str, new_id: &str) -> Result<Output> {
    validate_name("slide id", new_id)?;
    let _lock = project.lock()?;
    let mut deck = project.read_deck()?;
    let entries = project::parse_entries(&deck)?;
    let (index, entry) = project::resolve(&entries, id)?;
    let old_id = entry.id();
    let old_file = &entry.src;
    let new_file = format!("{SLIDES_DIR}/{new_id}.html");
    if entries.iter().any(|e| e.id() == new_id) {
        return Err(usage(format!(
            "id `{new_id}` is already in {DECK_FILE}; choose another id"
        )));
    }
    if Path::new(old_file).parent() != Some(Path::new(SLIDES_DIR)) {
        return Err(usage(format!("{old_file} is not in {SLIDES_DIR}/")));
    }
    let old_path = project.path(old_file);
    let new_path = project.path(&new_file);
    let moves_file = match (old_path.exists(), new_path.exists()) {
        (true, true) => {
            return Err(usage(format!(
                "{new_file} already exists; choose another id"
            )));
        }
        (false, false) => bail!("{old_file} does not exist\n  -> garrulous check --static"),
        (old_exists, _) => old_exists,
    };
    let old_notes = project.path(&notes_file(&old_id));
    let new_notes = project.path(&notes_file(new_id));
    let moves_notes = old_notes.exists();
    if moves_notes && new_notes.exists() {
        return Err(usage(format!(
            "{} already exists; choose another id",
            notes_file(new_id)
        )));
    }
    project::rename_entries(&mut deck, entry, new_id)?;
    let mut moves = vec![];
    if moves_file {
        moves.push((old_path, new_path));
    }
    if moves_notes {
        moves.push((old_notes, new_notes));
    }
    for (done, (from, to)) in moves.iter().enumerate() {
        if let Err(error) = rename_file(from, to) {
            undo_renames(&moves[..done])?;
            return Err(error);
        }
    }
    if let Err(error) = project.write_deck(deck) {
        undo_renames(&moves)?;
        return Err(error);
    }
    Ok(Output::ok(
        format!("renamed {old_id} to {new_id} (slide {})", index + 1),
        json!({ "ok": true, "id": new_id, "old_id": old_id, "file": new_file, "index": index + 1 }),
    ))
}

fn undo_renames(moves: &[(PathBuf, PathBuf)]) -> Result<()> {
    moves
        .iter()
        .try_for_each(|(from, to)| rename_file(to, from))
}

fn rename_file(from: &Path, to: &Path) -> Result<()> {
    std::fs::rename(from, to)
        .with_context(|| format!("cannot rename: {} to {}", shown(from), shown(to)))
}

pub fn remove_slide(project: &Project, id: &str, keep_file: bool) -> Result<Output> {
    let _lock = project.lock()?;
    let mut deck = project.read_deck()?;
    let entries = project::parse_entries(&deck)?;
    let (index, entry) = project::resolve(&entries, id)?;
    let removed_id = entry.id();
    let file = entry.src.clone();
    project::remove_entry(&mut deck, entry);
    let still_listed = project::parse_entries(&deck)?.iter().any(|e| e.src == file);
    project.write_deck(deck)?;
    let path = project.path(&file);
    let owned = path.is_file()
        && path
            .canonicalize()?
            .starts_with(project.path(SLIDES_DIR).canonicalize()?);
    let deleted = !keep_file && !still_listed && owned;
    let notes = notes_file(&removed_id);
    let notes_deleted = deleted && project.path(&notes).is_file();
    if deleted {
        remove_file(&path)?;
    }
    if notes_deleted {
        remove_file(&project.path(&notes))?;
    }
    Ok(Output::ok(
        format!(
            "removed {removed_id} (slide {}){}",
            index + 1,
            if deleted {
                match notes_deleted {
                    true => format!("; deleted {file}, {notes}"),
                    false => format!("; deleted {file}"),
                }
            } else {
                match path.exists() {
                    true => format!("; kept {file}"),
                    false => format!("; {file} did not exist"),
                }
            }
        ),
        json!({ "ok": true, "id": removed_id, "index": index + 1, "file": file, "deleted": deleted }),
    ))
}

pub fn export_notes(project: &Project, base: &Path, out: Option<PathBuf>) -> Result<Output> {
    let entries = project.entries()?;
    require_slides(&entries)?;
    let mut markdown = String::new();
    let mut rows = vec![];
    for (i, entry) in entries.iter().enumerate() {
        let html = std::fs::read_to_string(project.slide_path(entry)).unwrap_or_default();
        let meta = slide_meta(&html);
        let notes = project.notes(&entry.id())?;
        let heading = match &meta.title {
            Some(title) => format!("## {}. {} - {title}", i + 1, entry.id()),
            None => format!("## {}. {}", i + 1, entry.id()),
        };
        markdown.push_str(&format!(
            "{heading}\n\n{}\n\n",
            notes.as_deref().unwrap_or("_No notes._")
        ));
        rows.push(json!({ "index": i + 1, "id": entry.id(), "title": meta.title, "notes": notes }));
    }
    let markdown = format!("{}\n", markdown.trim_end());
    if out.as_deref() == Some(Path::new("-")) {
        return Ok(Output::ok(
            markdown.trim_end(),
            json!({ "ok": true, "slides": rows, "markdown": markdown }),
        ));
    }
    let file = output_path(project, base, out, "dist/notes.md");
    write_output(&file, &markdown)?;
    Ok(Output::ok(
        format!("wrote notes: {}", shown(&file)),
        json!({ "ok": true, "file": shown(&file), "slides": rows }),
    ))
}

pub fn templates(project: &Project) -> Result<Output> {
    let mut human = String::new();
    let mut rows = vec![];
    for name in project.template_names() {
        let path = project.template_path(&name);
        let html = std::fs::read_to_string(&path).unwrap_or_default();
        let layout = slide_meta(&html).layout;
        human.push_str(&format!(
            "{:<16} {}\n",
            name,
            layout
                .as_deref()
                .map(|l| format!("layout-{l}"))
                .unwrap_or_default()
        ));
        rows.push(json!({
            "name": name,
            "file": format!("{TEMPLATES_DIR}/{name}.html"),
            "layout": layout,
        }));
    }
    if rows.is_empty() {
        human.push_str(&format!("no templates in {TEMPLATES_DIR}/"));
    }
    Ok(Output::ok(
        human.trim_end(),
        json!({ "ok": true, "templates": rows }),
    ))
}

pub fn preset_list(project: Option<&Project>) -> Result<Output> {
    let current = project
        .map(|p| preset::read(&p.path(PRESET_DIR)))
        .transpose()?;
    let mut human = String::new();
    let mut rows = vec![];
    for preset in preset::listed() {
        let matches = current.as_ref().map(|files| *files == preset.files);
        let mark = if matches == Some(true) { "*" } else { " " };
        let origin = match (preset.origin, preset::shadows_builtin(&preset.name)) {
            (Origin::Builtin, _) => "built-in",
            (Origin::User, true) => "~/.garrulous (overrides built-in)",
            (Origin::User, false) => "~/.garrulous",
        };
        human.push_str(&format!(
            "{mark} {:<16} {origin}  {}\n",
            preset.name,
            counted(preset.files.len(), "file")
        ));
        rows.push(json!({
            "name": preset.name,
            "origin": preset.origin,
            "shadows_builtin": preset.origin == Origin::User && preset::shadows_builtin(&preset.name),
            "files": shown_all(preset.files.keys()),
            "matches_project": matches,
        }));
    }
    if project.is_some() {
        human.push_str("(* = identical to the current project)");
    }
    Ok(Output::ok(
        human.trim_end(),
        json!({ "ok": true, "presets": rows }),
    ))
}

pub fn preset_save(project: &Project, name: &str, force: bool) -> Result<Output> {
    validate_file_name("preset name", name)?;
    let dir = preset::user_dir(name)
        .context("cannot determine the home directory (-> set GARRULOUS_HOME)")?;
    if dir.exists() && !force {
        bail!(
            "{} already exists\n  -> overwrite: garrulous preset save {name} --force",
            shown(&dir)
        );
    }
    let files = preset::read(&project.path(PRESET_DIR))?;
    if files.is_empty() {
        bail!("{PRESET_DIR}/ is empty; nothing to save");
    }
    preset::replace(&dir, &files)?;
    let shadows = preset::shadows_builtin(name);
    Ok(Output::ok(
        format!(
            "saved: {} ({}){}\n  use: garrulous init <dir> --preset {name}",
            shown(&dir),
            counted(files.len(), "file"),
            if shadows {
                format!("\n  note: this takes precedence over the built-in `{name}`")
            } else {
                String::new()
            }
        ),
        json!({ "ok": true, "name": name, "dir": shown(&dir), "files": shown_all(files.keys()), "shadows_builtin": shadows }),
    ))
}

pub fn preset_apply(project: &Project, name: &str, force: bool) -> Result<Output> {
    let target = preset::load(name)?;
    let dir = project.path(PRESET_DIR);
    let current = preset::read(&dir)?;
    let changed = current != target.files;
    let edited = changed && !current.is_empty() && !preset::is_known(&current);
    if edited && !force {
        bail!(
            "aborted: {PRESET_DIR}/ has unsaved edits\n  -> keep them: garrulous preset save <name>\n  -> overwrite: add --force"
        );
    }
    if changed {
        refuse_links(&project.root, Path::new(PRESET_DIR))?;
        preset::replace(&dir, &target.files)?;
    }
    Ok(Output::ok(
        if changed {
            format!("applied {}", describe(&target))
        } else {
            format!(
                "nothing to change (already identical to {})",
                describe(&target)
            )
        },
        json!({ "ok": true, "preset": target.name, "changed": changed, "overwrote_edits": edited }),
    ))
}

pub fn check(project: &Project, render: bool) -> Result<Output> {
    let report = check::run(project, render)?;
    let mut human = String::new();
    for issue in &report.issues {
        let severity = match issue.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        human.push_str(&format!(
            "{severity}[{}] {}: {}\n",
            issue.code, issue.file, issue.message
        ));
        if let Some(target) = &issue.target {
            human.push_str(&format!("    at {target}\n"));
        }
    }
    human.push_str(&format!(
        "{}, {}{}",
        counted(report.errors, "error"),
        counted(report.warnings, "warning"),
        if report.rendered {
            ""
        } else {
            " (render checks skipped)"
        }
    ));
    Ok(Output {
        human,
        exit: if report.ok { 0 } else { 1 },
        json: serde_json::to_value(&report)?,
    })
}

fn output_path(project: &Project, base: &Path, out: Option<PathBuf>, default: &str) -> PathBuf {
    match out {
        Some(p) if p.is_absolute() => p,
        Some(p) => std::env::current_dir()
            .map(|c| c.join(base))
            .unwrap_or_else(|_| base.to_path_buf())
            .join(p),
        None => project.path(default),
    }
}

fn write_output(file: &Path, contents: impl AsRef<[u8]>) -> Result<()> {
    if file.is_dir() {
        bail!(
            "cannot write: {} is a directory\n  -> pass a file name to -o",
            shown(file)
        );
    }
    write_file(file, contents)
}

fn counted(n: usize, noun: &str) -> String {
    format!("{n} {noun}{}", if n == 1 { "" } else { "s" })
}

fn require_slides(entries: &[Entry]) -> Result<()> {
    if entries.is_empty() {
        bail!("no slides yet (-> garrulous add <id>)");
    }
    Ok(())
}

pub fn export_pdf(project: &Project, base: &Path, out: Option<PathBuf>) -> Result<Output> {
    let entries = project.entries()?;
    require_slides(&entries)?;
    let paths = project.rendered_paths(&entries)?;
    let session = Session::launch()?;
    session.open_slides(&paths)?;
    let pdf = session.pdf()?;
    drop(session);

    let name = project
        .root
        .file_name()
        .map_or_else(|| "deck".into(), |name| name.to_string_lossy().into_owned());
    let out = output_path(project, base, out, &format!("dist/{name}.pdf"));
    write_output(&out, pdf)?;
    Ok(Output::ok(
        format!("wrote PDF: {} ({} pages)", shown(&out), entries.len()),
        json!({ "ok": true, "file": shown(&out), "pages": entries.len() }),
    ))
}

fn select<'a>(entries: &'a [Entry], slides: Option<&str>) -> Result<Vec<(usize, &'a Entry)>> {
    require_slides(entries)?;
    match slides {
        Some(list) => {
            let keys: Vec<&str> = list
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            if keys.is_empty() {
                return Err(usage("--slides names no slides\n  -> list: garrulous list"));
            }
            keys.into_iter()
                .map(|key| project::resolve(entries, key))
                .collect()
        }
        None => Ok(entries.iter().enumerate().collect()),
    }
}

pub fn export_images(
    project: &Project,
    base: &Path,
    format: ImageFormat,
    slides: Option<String>,
    out: Option<PathBuf>,
) -> Result<Output> {
    let entries = project.entries()?;
    let selected = select(&entries, slides.as_deref())?;
    let targets: Vec<Entry> = selected.iter().map(|(_, e)| (*e).clone()).collect();
    let paths = project.rendered_paths(&targets)?;
    let session = Session::launch()?;
    session.open_slides(&paths)?;
    let images = session.screenshots(format)?;

    let (default_dir, extension) = match format {
        ImageFormat::Png => ("dist/png", "png"),
        ImageFormat::Jpeg { .. } => ("dist/jpeg", "jpg"),
    };
    let dir = output_path(project, base, out, default_dir);
    create_dir(&dir)?;
    let width = entries.len().to_string().len().max(2);
    let mut files = vec![];
    for ((index, entry), image) in selected.iter().zip(images) {
        let file = dir.join(format!("{:0width$}-{}.{extension}", index + 1, entry.id()));
        write_file(&file, image)?;
        files.push(shown(&file));
    }
    let human = files.join("\n");
    Ok(Output::ok(
        human,
        json!({ "ok": true, "files": files, "width": browser::WIDTH, "height": browser::HEIGHT }),
    ))
}

pub fn export_sheet(
    project: &Project,
    base: &Path,
    slides: Option<String>,
    out: Option<PathBuf>,
) -> Result<Output> {
    let entries = project.entries()?;
    let selected = select(&entries, slides.as_deref())?;
    let targets: Vec<Entry> = selected.iter().map(|(_, e)| (*e).clone()).collect();
    let labels: Vec<String> = selected
        .iter()
        .map(|(index, entry)| format!("{}  {}", index + 1, entry.id()))
        .collect();
    let paths = project.rendered_paths(&targets)?;
    let session = Session::launch()?;
    session.open_slides(&paths)?;
    let images = session.sheets(&labels)?;

    let dir = output_path(project, base, out, "dist/sheet");
    create_dir(&dir)?;
    let width = images.len().to_string().len().max(2);
    let mut files = vec![];
    for (index, image) in images.into_iter().enumerate() {
        let file = dir.join(format!("{:0width$}.png", index + 1));
        write_file(&file, image)?;
        files.push(shown(&file));
    }
    let human = files.join("\n");
    Ok(Output::ok(human, json!({ "ok": true, "files": files })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gitignore_gains_the_pattern_once() {
        assert_eq!(with_ignored("a", "dist/").as_deref(), Some("a\ndist/\n"));
        assert_eq!(with_ignored("", "dist/").as_deref(), Some("dist/\n"));
        assert_eq!(with_ignored("/dist\n", "dist/"), None);
    }
}
