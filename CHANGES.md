# Changes

## Unreleased

- Fix HTML in decks, slides and notes being misread in some cases, such as markup in comments or scripts, unquoted attributes and character references.

## 0.3.0

- Move speaker notes from slides to optional files, `notes/<id>.html`. `update` moves existing notes and deletes notes in templates.
- Require all text files to be UTF-8; `check` reports others.
- Speed up page turning in `deck.html` and the presenter view.
- Add an elapsed timer to the presenter view.
- Fix commands occasionally failing when several are run at the same time.

## 0.2.0

- Add `rename`.
- Prefer Google Chrome over Chromium on Linux.

## 0.1.1

- Simplify the names of release files.

## 0.1.0

- Initial release.
