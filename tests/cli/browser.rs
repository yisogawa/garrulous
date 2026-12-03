use crate::support::Sandbox;
use std::fs;
use std::time::{Duration, Instant};

#[test]
fn every_template_is_clean_and_exported() {
    let s = Sandbox::new("export");
    let templates: Vec<String> = s.ok(&["templates"])["templates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .filter(|name| name != "title")
        .collect();
    for name in &templates {
        s.ok(&["add", name, "--template", name]);
    }
    assert!(s.issues(&["check"]).is_empty());

    let slides = templates.len() + 1;
    assert_eq!(s.ok(&["export", "pdf"])["pages"], slides);
    assert!(
        fs::read(s.path("dist/deck.pdf"))
            .unwrap()
            .starts_with(b"%PDF-")
    );

    s.ok(&["export", "png"]);
    let png = fs::read(s.path("dist/png/01-title.png")).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    assert_eq!(png[16..24], [0, 0, 7, 128, 0, 0, 4, 56]);

    s.ok(&["export", "jpeg", "--quality", "80"]);
    assert!(
        fs::read(s.path("dist/jpeg/01-title.jpg"))
            .unwrap()
            .starts_with(b"\xff\xd8")
    );
    for dir in ["png", "jpeg"] {
        assert_eq!(
            fs::read_dir(s.path("dist").join(dir)).unwrap().count(),
            slides
        );
    }

    s.ok(&["export", "sheet"]);
    assert!(s.path("dist/sheet/01.png").exists());
}

#[test]
fn rendered_problems_are_reported() {
    let s = Sandbox::new("rendered-problems");
    s.write_slide(
        "title",
        "<p style=\"font-size: 0.5cqw\">small</p><div style=\"height: 80cqw\">tall</div>",
    );
    let issues = s.issues(&["check"]);
    for code in ["overflow", "font-too-small"] {
        assert!(issues.iter().any(|i| i == code), "{issues:?}");
    }
}

#[test]
fn dialogs_do_not_block() {
    let s = Sandbox::new("dialogs");
    s.write_slide(
        "title",
        "<p>x</p><script>alert(1); confirm(1); prompt(1);</script>",
    );
    assert!(s.issues(&["check"]).is_empty());
}

#[test]
fn lazy_images_are_loaded() {
    let s = Sandbox::new("lazy-images");
    for i in 0..8 {
        let id = format!("s{i}");
        s.write_slide(
            &id,
            "<img loading=\"lazy\" src=\"../preset/assets/placeholder.svg\" alt=\"\" style=\"width: 40cqw\">",
        );
        s.ok(&["add", &id]);
    }
    assert!(s.issues(&["check"]).is_empty());
    s.ok(&["export", "png"]);
}

#[test]
fn unusual_paths_work() {
    let mut s = Sandbox::empty("unusual-paths");
    s.deck = s.root.join("資料 #1 100% v1.5");
    s.ok(&["init", s.deck.to_str().unwrap()]);
    assert!(s.issues(&["check"]).is_empty());
    s.ok(&["export", "pdf"]);
    assert!(s.path("dist/資料 #1 100% v1.5.pdf").exists());
}

#[test]
fn launch_failure_is_reported_quickly() {
    let s = Sandbox::new("launch-failure");
    let started = Instant::now();
    let output = s
        .command(&["check"])
        .env("GARRULOUS_CHROME", env!("CARGO_BIN_EXE_garrulous"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(3));
    let message = String::from_utf8(output.stderr).unwrap();
    assert!(message.contains("GARRULOUS_CHROME"), "{message}");
    assert!(started.elapsed() < Duration::from_secs(30));
}
