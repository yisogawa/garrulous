# garrulous

A CLI that generates HTML slides, designed to be used by AI.

- Express structure and specifications through the directory layout and code. Do not document anything that can be learned from the codebase, and do not write comments (in Rust, CSS, HTML or JS).
- Exceptions are the user-facing docs: `README.md` and `README.ja.md` (for humans; keep their contents in sync) and `resources/AGENTS.template.md` (for AI).
- After every change, make sure `cargo fmt`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass.
- When verifying behavior, point `GARRULOUS_HOME` at a scratch area and leave the real `~/.garrulous` untouched.
- CLI output and generated artifacts are in English. Use only ASCII in CLI output messages.
- Errors state the cause and, unless obvious, the next action after `->`.
- Before a release, download the `test-output-*` artifacts of the CI run for the release commit, and look at the exported images and PDFs of every OS.
