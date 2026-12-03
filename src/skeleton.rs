use include_dir::{Dir, include_dir};
use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::project::{HEADER, NOTES_HEADER};

static SKELETON: Dir = include_dir!("$CARGO_MANIFEST_DIR/resources/skeleton");
const AGENTS_TEMPLATE: &str = include_str!("../resources/AGENTS.template.md");

pub type FileSet = BTreeMap<PathBuf, Vec<u8>>;

pub fn files() -> FileSet {
    let mut files = FileSet::new();
    collect(&SKELETON, &mut files);
    files
}

fn collect(dir: &Dir, out: &mut FileSet) {
    for file in dir.files() {
        out.insert(file.path().to_path_buf(), file.contents().to_vec());
    }
    for sub in dir.dirs() {
        collect(sub, out);
    }
}

pub fn agents_md() -> String {
    AGENTS_TEMPLATE
        .replace("{{header}}", HEADER)
        .replace("{{notes_header}}", NOTES_HEADER)
}
