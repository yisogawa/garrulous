# garrulous

English | [日本語](README.ja.md)

A CLI that lets AI agents build HTML slides. View the slides in a browser and present directly from it.

- **Plain HTML and CSS:** One file per slide. No server, no build; just open `deck.html` in a browser.
- **Leave the editing to AI:** The CLI also checks for overflow, overlap, broken image links and more, so the AI notices problems right away.
- **Few tokens:** The AI only runs commands and reads and writes files. The guide it reads first is about 7 KB.
- **Reusable styles:** Save color palettes, slide components, images and more as a preset, and use them in your next deck.
- **Export:** PDF, PNG and JPEG are supported.
- **Works locally:** It is just a file editing tool, so no network is needed.

## Requirements

- Linux, macOS or Windows (macOS is untested)
- Browser used by the CLI: Google Chrome, Microsoft Edge or Chromium, version 125 or later. If it is not found automatically, set the environment variable `GARRULOUS_CHROME` to the path of the executable.
- Browser for viewing: Chrome 125 or later, Edge 125 or later, Firefox 128 or later, or Safari 18 or later
- An AI agent of your choice

To build from source:

- Rust 1.88 or later

## Installation

### Prebuilt binary

Download the file for your environment from [Releases](https://github.com/yisogawa/garrulous/releases), extract it, and put `garrulous` in a directory on your PATH. To update, replace it with the new one.

The binaries are not signed, so macOS or Windows may show a warning on first run.

### Build from source

```sh
cargo install --git https://github.com/yisogawa/garrulous
```

This installs to `~/.cargo/bin`. To update, run the same command again.

## Usage

Ask an AI agent that can use a shell:

> Make slides about X with the `garrulous` command.

Review the result in `deck.html`, and tell the AI what to fix.

| In `deck.html` | |
|---|---|
| Click | Detail view (with notes) |
| `F` | Present in full screen |
| `P` | Open the presenter view (notes and next slide) in a separate window |
| `O` | Open the file of the slide in detail view |
| `Esc` | Go back to the previous screen |

To share a deck, export it to PDF or hand over the whole directory.

## Directories

### Deck

| Path | Contents |
|---|---|
| `deck.html` | Screen for viewing and presenting. Holds the title and slide order |
| `slides/` | Slides |
| `assets/`, `style.css` | Images and CSS specific to the deck |
| `preset/` | Style (colors, fonts, components, templates, logo, etc.) |
| `system/`, `AGENTS.md` | Files managed by garrulous |
| `dist/` | Exported PDF and images. Safe to delete |

After updating garrulous, run `garrulous update` in each deck to refresh `system/`, `AGENTS.md` and the screen of `deck.html`. Other files, and the title and slide order in `deck.html`, stay unchanged. Keeping decks under version control such as Git is recommended.

### `~/.garrulous/`

Saved presets go in `presets/<name>/` (same contents as `preset/` in a deck). To use another location, set the environment variable `GARRULOUS_HOME`.

```sh
garrulous preset save my-style
garrulous init new-deck --preset my-style
```

A preset saved as `default` is used by default for new projects. `preset/` in a deck is a copy, so changing a saved preset does not affect existing decks.

## Notes

- Scripts in slides are executed. Do not open decks or presets you do not trust.
- Fonts are not embedded, so the appearance varies by viewing environment. Export to PDF if it must look the same everywhere.

## License

[MIT](LICENSE.md)
