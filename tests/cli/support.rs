use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub const HEADER: &str =
    r#"<!doctype html><meta charset="utf-8"><link rel="stylesheet" href="../system/main.css">"#;

pub const NOTES_HEADER: &str =
    r#"<!doctype html><meta charset="utf-8"><link rel="stylesheet" href="../system/notes.css">"#;

pub struct Sandbox {
    pub root: PathBuf,
    pub deck: PathBuf,
}

impl Sandbox {
    pub fn empty(name: &str) -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        if root.exists() {
            fs::remove_dir_all(&root).unwrap();
        }
        fs::create_dir_all(&root).unwrap();
        let deck = root.join("deck");
        Self { root, deck }
    }

    pub fn new(name: &str) -> Self {
        let sandbox = Self::empty(name);
        sandbox.ok(&["init", sandbox.deck.to_str().unwrap()]);
        sandbox
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_garrulous"));
        command
            .current_dir(&self.root)
            .env("GARRULOUS_HOME", self.root.join("home"))
            .arg("--json");
        if args[0] != "init" {
            command.arg("-C").arg(&self.deck);
        }
        command.args(args);
        command
    }

    pub fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    pub fn ok(&self, args: &[&str]) -> Value {
        let output = self.run(args);
        assert!(output.status.success(), "{args:?}: {output:?}");
        serde_json::from_slice(&output.stdout).unwrap()
    }

    pub fn fail(&self, args: &[&str], code: i32) -> String {
        let output = self.run(args);
        assert_eq!(output.status.code(), Some(code), "{args:?}: {output:?}");
        String::from_utf8(output.stderr).unwrap()
    }

    pub fn issues(&self, args: &[&str]) -> Vec<String> {
        let output = self.run(args);
        let report: Value = serde_json::from_slice(&output.stdout)
            .unwrap_or_else(|_| panic!("{args:?}: {output:?}"));
        report["issues"]
            .as_array()
            .unwrap_or_else(|| panic!("{args:?}: {output:?}"))
            .iter()
            .map(|issue| issue["code"].as_str().unwrap().to_string())
            .collect()
    }

    pub fn ids(&self) -> Vec<String> {
        self.ok(&["list"])["slides"]
            .as_array()
            .unwrap()
            .iter()
            .map(|slide| slide["id"].as_str().unwrap().to_string())
            .collect()
    }

    pub fn path(&self, rel: &str) -> PathBuf {
        self.deck.join(rel)
    }

    pub fn read(&self, rel: &str) -> String {
        fs::read_to_string(self.path(rel)).unwrap()
    }

    pub fn write(&self, rel: &str, contents: &str) {
        fs::write(self.path(rel), contents).unwrap();
    }

    pub fn write_slide(&self, id: &str, body: &str) {
        self.write(
            &format!("slides/{id}.html"),
            &format!(
                "{HEADER}\n<section class=\"slide layout-content\" lang=\"en\">\n<h2>{id}</h2>\n{body}\n</section>\n"
            ),
        );
    }
}
