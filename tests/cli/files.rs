use crate::support::{NOTES_HEADER, Sandbox};
use std::fs;
use std::io::Read;

#[test]
fn init_creates_a_clean_deck() {
    let s = Sandbox::empty("init");
    let output = s.ok(&["init", s.deck.to_str().unwrap(), "--title", "A & <B>"]);
    assert!(output["guide"].as_str().unwrap().ends_with("AGENTS.md"));
    assert!(
        s.read("deck.html")
            .contains("<title>A &amp; &lt;B&gt;</title>")
    );
    assert!(s.read(".gitignore").contains("dist/"));
    assert!(s.issues(&["check", "--static"]).is_empty());
}

#[test]
fn init_keeps_unreadable_gitignore() {
    let s = Sandbox::empty("init-gitignore");
    fs::create_dir_all(&s.deck).unwrap();
    fs::write(s.path(".gitignore"), b"caf\xe9/\n").unwrap();
    s.fail(&["init", s.deck.to_str().unwrap()], 3);
    assert_eq!(fs::read(s.path(".gitignore")).unwrap(), b"caf\xe9/\n");
    assert!(!s.path("deck.html").exists());
}

#[test]
fn slides_are_added_moved_renamed_and_removed() {
    let s = Sandbox::new("slides");
    s.ok(&["add", "one"]);
    s.ok(&["add", "two", "--template", "quote", "--after", "title"]);
    assert_eq!(s.ids(), ["title", "two", "one"]);
    s.ok(&["move", "one", "--to", "1"]);
    s.ok(&["move", "title", "--after", "two"]);
    assert_eq!(s.ids(), ["one", "two", "title"]);
    s.ok(&["move", "title", "--before", "2"]);
    assert_eq!(s.ids(), ["one", "title", "two"]);
    let contents = s.read("slides/title.html");
    s.ok(&["rename", "title", "intro"]);
    assert_eq!(s.ids(), ["one", "intro", "two"]);
    assert_eq!(s.read("slides/intro.html"), contents);
    s.ok(&["remove", "one"]);
    s.ok(&["remove", "two", "--keep-file"]);
    assert_eq!(s.ids(), ["intro"]);
    assert!(!s.path("slides/one.html").exists());
    assert!(s.path("slides/two.html").exists());
}

#[test]
fn bad_names_are_refused() {
    let s = Sandbox::new("bad-names");
    s.ok(&["add", "one"]);
    let deck = s.read("deck.html");
    for args in [
        &["add", "one"][..],
        &["add", "../x"],
        &["add", "Upper"],
        &["add", "x", "--template", "../title"],
        &["add", "x", "--template", "none"],
        &["add", "x", "--after", "none"],
        &["move", "one", "--to", "9"],
        &["rename", "one", "title"],
        &["rename", "one", "Upper"],
        &["rename", "none", "x"],
        &["remove", "none"],
        &["export", "png", "--slides", ","],
        &["export", "jpeg", "--quality", "101"],
    ] {
        s.fail(args, 2);
    }
    assert_eq!(s.read("deck.html"), deck);
}

#[test]
fn files_changed_by_hand_are_reported_and_repaired() {
    let s = Sandbox::new("repair");
    s.ok(&["add", "one"]);
    s.ok(&["add", "last"]);
    s.write_slide("extra", "<p>Extra</p>");
    let contents = s.read("slides/extra.html");
    fs::rename(s.path("slides/one.html"), s.path("slides/uno.html")).unwrap();
    assert_eq!(
        s.issues(&["check", "--static"]),
        ["slide-missing", "slide-orphan", "slide-orphan"]
    );
    s.fail(&["add", "extra", "--template", "content"], 2);
    s.fail(&["rename", "last", "extra"], 2);
    s.ok(&["rename", "one", "uno"]);
    s.ok(&["add", "extra", "--after", "title"]);
    assert_eq!(s.ids(), ["title", "extra", "uno", "last"]);
    assert_eq!(s.read("slides/extra.html"), contents);
    assert!(s.issues(&["check", "--static"]).is_empty());
}

#[test]
fn concurrent_adds_are_all_registered() {
    let s = Sandbox::new("concurrent");
    let children: Vec<_> = (0..12)
        .map(|i| {
            s.command(&["add", &format!("s{i}")])
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        })
        .collect();
    for mut child in children {
        assert!(child.wait().unwrap().success());
    }
    assert_eq!(s.ids().len(), 13);
}

#[test]
fn open_readers_keep_a_whole_deck() {
    let s = Sandbox::new("open-readers");
    let before = s.read("deck.html");
    let mut reader = fs::File::open(s.path("deck.html")).unwrap();
    s.ok(&["add", "one"]);
    let mut seen = String::new();
    reader.read_to_string(&mut seen).unwrap();
    assert!(seen == before);
    assert_eq!(s.ids(), ["title", "one"]);

    s.write(
        "deck.html",
        &s.read("deck.html").replace("</body>", "<p></p></body>"),
    );
    let before = s.read("deck.html");
    let mut reader = fs::File::open(s.path("deck.html")).unwrap();
    s.ok(&["update"]);
    let mut seen = String::new();
    reader.read_to_string(&mut seen).unwrap();
    assert!(seen == before);
    assert!(s.read("deck.html") != before);
    assert!(
        fs::read_dir(&s.deck).unwrap().all(|entry| entry
            .unwrap()
            .path()
            .extension()
            .is_none_or(|x| x != "tmp"))
    );
}

#[cfg(unix)]
#[test]
fn replacing_the_deck_keeps_links_and_permissions() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let s = Sandbox::new("replace-deck");
    let real = s.root.join("real.html");
    fs::rename(s.path("deck.html"), &real).unwrap();
    symlink(&real, s.path("deck.html")).unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
    s.ok(&["add", "one"]);
    assert!(s.path("deck.html").is_symlink());
    assert_eq!(
        fs::metadata(&real).unwrap().permissions().mode() & 0o777,
        0o640
    );
    assert_eq!(s.ids(), ["title", "one"]);
}

#[test]
fn static_check_finds_broken_references() {
    let s = Sandbox::new("static-check");
    s.write(
        "assets/my image.svg",
        "<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
    );
    s.write_slide(
        "title",
        "<!-- <img src=\"no.png\"> --><img src=\"../assets/my%20image.svg\" alt=\"\">",
    );
    assert!(s.issues(&["check", "--static"]).is_empty());
    fs::write(s.path("notes/title.html"), b"\x82\xa0").unwrap();
    assert_eq!(s.issues(&["check", "--static"]), ["encoding-invalid"]);
    fs::remove_file(s.path("notes/title.html")).unwrap();
    s.write_slide(
        "title",
        "<img src=\"no.png\" alt=\"\"><p class=\"typo\">x</p>",
    );
    assert_eq!(
        s.issues(&["check", "--static"]),
        ["class-unknown", "image-missing"]
    );
    s.fail(&["check", "--static"], 1);
}

#[test]
fn update_restores_owned_files_only() {
    let s = Sandbox::new("update");
    s.ok(&["add", "one"]);
    let deck = s.read("deck.html");
    let system = s.read("system/base.css");
    s.write("system/base.css", "changed");
    s.write("system/extra.css", "extra");
    s.write("style.css", "/* mine */");
    s.write("deck.html", &deck.replace("</style>", ".old {}</style>"));
    s.ok(&["update", "--dry-run"]);
    assert_eq!(s.read("system/base.css"), "changed");
    s.ok(&["update"]);
    assert_eq!(s.read("system/base.css"), system);
    assert!(!s.path("system/extra.css").exists());
    assert_eq!(s.read("style.css"), "/* mine */");
    assert_eq!(s.read("deck.html"), deck);
    assert_eq!(s.ids(), ["title", "one"]);
}

#[test]
fn notes_follow_their_slides() {
    let s = Sandbox::new("notes-follow");
    s.write("notes/title.html", &format!("{NOTES_HEADER}\nHello"));
    s.ok(&["rename", "title", "intro"]);
    assert!(!s.path("notes/title.html").exists());
    assert_eq!(s.read("notes/intro.html"), format!("{NOTES_HEADER}\nHello"));
    s.write("notes/other.html", "Other");
    assert_eq!(
        s.issues(&["check", "--static"]),
        ["header-modified", "notes-orphan"]
    );
    s.fail(&["rename", "intro", "other"], 2);
    assert!(s.path("slides/intro.html").exists());
    s.ok(&["remove", "intro", "--keep-file"]);
    assert!(s.path("notes/intro.html").exists());
    s.ok(&["add", "intro"]);
    s.ok(&["remove", "intro"]);
    assert!(!s.path("notes/intro.html").exists());
    assert_eq!(s.read("notes/other.html"), "Other");
}

#[test]
fn update_moves_notes_out_of_slides() {
    let s = Sandbox::new("update-notes");
    let template = s.read("preset/templates/content.html");
    let with_notes = |text: &str| {
        template.replace(
            "</section>",
            &format!("  <aside class=\"notes\" id=\"notes\">{text}</aside>\n</section>"),
        )
    };
    s.write("preset/templates/content.html", &with_notes(""));
    s.write("slides/title.html", &with_notes("<p>Hello</p>"));
    assert!(
        s.issues(&["check", "--static"])
            .contains(&"notes-inline".to_string())
    );
    s.write("notes/title.html", "Existing");
    s.write("system/base.css", "changed");
    assert!(s.fail(&["update"], 3).contains("notes/title.html"));
    assert_eq!(s.read("notes/title.html"), "Existing");
    assert_eq!(s.read("system/base.css"), "changed");
    fs::remove_file(s.path("notes/title.html")).unwrap();
    s.ok(&["update", "--dry-run"]);
    assert!(!s.path("notes/title.html").exists());
    s.ok(&["update"]);
    assert_eq!(
        s.read("notes/title.html"),
        format!("{NOTES_HEADER}\n<p>Hello</p>\n")
    );
    assert_eq!(s.read("slides/title.html"), template);
    assert_eq!(s.read("preset/templates/content.html"), template);
    assert!(s.issues(&["check", "--static"]).is_empty());
    assert_eq!(s.ok(&["update"])["updated"].as_array().unwrap().len(), 0);
}

#[cfg(unix)]
#[test]
fn linked_directories_are_refused() {
    let s = Sandbox::new("links");
    let victim = s.root.join("victim");
    fs::create_dir_all(&victim).unwrap();
    fs::write(victim.join("a"), "a").unwrap();
    for (dir, args) in [
        ("system", &["update"][..]),
        ("preset", &["preset", "apply", "default", "--force"]),
    ] {
        fs::remove_dir_all(s.path(dir)).unwrap();
        std::os::unix::fs::symlink(&victim, s.path(dir)).unwrap();
        assert!(!s.run(args).status.success());
    }
    assert_eq!(fs::read_dir(&victim).unwrap().count(), 1);
    assert_eq!(fs::read_to_string(victim.join("a")).unwrap(), "a");
}

#[test]
fn presets_are_saved_and_applied() {
    let s = Sandbox::new("presets");
    s.write("preset/style.css", ".mine { color: red }");
    s.ok(&["preset", "save", "mine"]);
    s.fail(&["preset", "save", "mine"], 3);
    let saved = s.root.join("home/presets/mine");
    fs::create_dir_all(saved.join(".git")).unwrap();
    fs::write(saved.join(".git/HEAD"), "ref").unwrap();
    fs::write(saved.join("stale.css"), "").unwrap();
    s.ok(&["preset", "save", "mine", "--force"]);
    assert!(saved.join(".git/HEAD").exists());
    assert!(!saved.join("stale.css").exists());

    s.ok(&["preset", "apply", "default"]);
    assert!(!s.read("preset/style.css").contains(".mine"));
    s.write("preset/theme.css", "edited");
    let refused = s.run(&["preset", "apply", "mine"]);
    assert!(!refused.status.success());
    assert_eq!(s.read("preset/theme.css"), "edited");
    s.ok(&["preset", "apply", "mine", "--force"]);
    assert_eq!(s.read("preset/style.css"), ".mine { color: red }");

    let other = s.root.join("other");
    s.ok(&["init", other.to_str().unwrap(), "--preset", "mine"]);
    assert_eq!(
        fs::read_to_string(other.join("preset/style.css")).unwrap(),
        ".mine { color: red }"
    );
    assert!(!other.join("preset/.git").exists());
}

#[test]
fn preset_replacement_survives_letter_case_changes() {
    let s = Sandbox::new("preset-case");
    s.write("preset/assets/Logo.svg", "old");
    s.ok(&["preset", "save", "mine"]);
    fs::remove_file(s.path("preset/assets/Logo.svg")).unwrap();
    s.write("preset/assets/logo.svg", "new");
    s.ok(&["preset", "save", "mine", "--force"]);
    let assets = s.root.join("home/presets/mine/assets");
    assert_eq!(fs::read_to_string(assets.join("logo.svg")).unwrap(), "new");
}

#[test]
fn notes_and_listings_are_exported() {
    let s = Sandbox::new("notes");
    s.write_slide("title", "<p>x</p>");
    s.ok(&["add", "two"]);
    s.write(
        "notes/title.html",
        &format!("{NOTES_HEADER}\n<p>A</p>\n\n<ul><li>b &lt; c</li></ul>\n"),
    );
    s.ok(&["export", "notes"]);
    assert_eq!(
        s.read("dist/notes.md"),
        "## 1. title - title\n\nA\n\n- b < c\n\n## 2. two - Heading\n\n_No notes._\n"
    );
    assert!(
        !s.ok(&["templates"])["templates"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(!s.run(&["docs"]).stdout.is_empty());
}
