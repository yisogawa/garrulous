# HTML slide deck

This directory is one slide deck, managed with the `garrulous` CLI. Commands: `garrulous --help`; options: `garrulous <command> --help`.

| Path | Content | Managed by |
|---|---|---|
| `deck.html` | Page that shows the slides: deck title (`<title>`), slide order (iframes in `<main id="slides">`), viewer code | you: title, order (by hand or `garrulous move`); garrulous: the rest |
| `slides/<id>.html` | One slide per file | you |
| `notes/<id>.html` | Speaker notes of the slide (optional) | you |
| `style.css`, `assets/` | CSS and files (images etc.) for this deck only | you |
| `preset/` | The preset, a style reusable in other decks: `theme.css` (colors, fonts), `style.css` (other CSS), `templates/` (slide files that `garrulous add` copies), `assets/` | you |
| `system/`, `AGENTS.md` | Base CSS, this guide | garrulous |

Do not edit what garrulous manages: `garrulous update`, run after upgrading garrulous, overwrites it and converts slides and templates to the current format. Change the look in the other CSS files. Precedence, regardless of selector specificity: `style.css` > `preset/style.css` > `preset/theme.css` > `system/`.

All text files are UTF-8.

## Workflow

1. See what exists: `garrulous list` (slides), `garrulous templates` (starting HTML, named after the layouts below by default), `preset/style.css`, `style.css`.
2. `garrulous add <id> --template <name> [--after <id>]`, then replace all sample text in `slides/<id>.html`. Ids use lowercase letters, digits and hyphens. Reorder, rename and delete with `garrulous move` / `rename` / `remove`.
3. `garrulous check` finds content past the slide edge, clipped or overlapping content, missing images, small text, undefined classes etc. Fix errors (exit code 1) and review warnings. When content does not fit, cut or split content before shrinking text.
4. Look at the result: `garrulous export png --slides <id,...>` writes one image per slide to `dist/png/`; `garrulous export sheet` puts 12 slides in each image in `dist/sheet/`, to compare slides.
5. Deliver: open `deck.html` in a browser (keys: F fullscreen, P window with speaker notes and next slide), or `garrulous export pdf` (`dist/<directory name>.pdf`) / `export jpeg` (`dist/jpeg/`; smaller than PNG for photos).

## Slides

```html
{{header}}
<section class="slide layout-content">
  <h2>Heading</h2>
  <p>Content</p>
  <footer>Source</footer>
</section>
```

- Keep line 1 exactly as is; it loads all CSS files. Below it, an optional `<style>` and one `<section>` with one layout class.
- Set the language on the section (e.g. `lang="ja"`).
- `<footer>` (small text at the bottom) is optional.
- Paths are relative to `slides/`: `../assets/x.png`, `../preset/assets/x.svg`. `url()` in CSS is relative to the CSS file.
- A slide is 1920x1080 and scales with the window: size everything in `cqw` (1% of the slide width, 19.2px). Text sizes in cqw: body 2.6, h1 5.6, h2 3.8, h3 3, table and code block 2, minimum 1.25.
- Slides are separate documents: `<style>` and `<script>` affect only their own slide. A slide's `<style>` ranks with `style.css`.
- `class="bleed"` only silences the edge and overlap checks for an element and its contents; position it yourself. Elements without text or media are not edge-checked.

Speaker notes are HTML too, with their own fixed line 1. CSS of slides does not apply to them.

```html
{{notes_header}}
<p>Text</p>
```

| Layout | Content |
|---|---|
| `layout-title` | `h1`, `p.subtitle`, `p.meta` |
| `layout-section` | `p.eyebrow` (label above the heading), `h2`, `p`; solid background |
| `layout-content` | `h2`, then anything, stacked vertically |
| `layout-two-col` | `h2`, optional `p`, two `div.col` |
| `layout-image-left` | `figure > img` (cropped to fill the left 45%), `div.body` with `h2` and text |
| `layout-image-full` | `img` (cropped to fill the slide), `div.caption` with `h2`, `p` |
| `layout-quote` | `blockquote`, `p.cite` |

To add a layout, define `.layout-<name>` in `preset/style.css`. To add a template, put a file in the slide format in `preset/templates/`, with paths as seen from `slides/`.

## Styling

Standard HTML elements are styled. There are no ready-made cards or callouts; compose them from the classes below. Colors come in three families, written `{f}`: `neutral`, `primary`, `accent`.

| Class | Effect |
|---|---|
| `{f}` | Color family for titles, `em`, links, list markers and table headers inside the element (default `primary`) |
| `bg-{f}-subtle`, `bg-{f}-strong`, `bg-none` | Light / solid / no fill; text color adapts |
| `text-{f}`, `text-muted` | Text color |
| `small`, `large` | Text 2.2 / 3.2cqw |
| `border-{f}-subtle`, `border-{f}-strong`, `border-thick`, `border-none` | Light / solid border; thicker (added to either) / no border |
| `rounded`, `rounded-full`, `rounded-none` | Rounded / pill / square corners |
| `p-none`, `p-small`, `p-large` | No / less / more padding than the automatic one (below) |
| `row` | Children side by side, equal widths; set `grid-template-columns` for other widths |
| `stack` | Children stacked with a gap |
| `num` (`td`, `th`) | Right-aligned numbers |

```html
<div class="row">
  <div class="bg-accent-subtle rounded"><h3>Filled</h3><p>Text</p></div>
  <div class="border-primary-strong"><h3 class="text-primary">Outlined</h3><p>Text</p></div>
</div>
```

- Elements with a fill or border get padding, and spacing between their children, automatically (not slides, tables, images).
- Fit an image into the remaining height: `<figure style="flex: 1; min-height: 0"><img ...></figure>` directly in `layout-content`.
- One-off values: `style` attribute. Repeated combinations: a class in `preset/style.css`, or `style.css` if specific to this deck.

### Colors and fonts

Set on `:root` in `preset/theme.css`: `--seed-neutral`, `--seed-primary`, `--seed-accent` (one base color per family; all other colors derive from them), `--font-sans`, `--font-heading`, `--font-mono`, `--heading-weight`, `--radius` (corners).

In CSS, use the derived variables, which can also be set directly to override them:

- `--{f}-text`, `--{f}-border` (light); `--{f}-subtle` (light fill), `--{f}-strong` (solid fill), and the text on them, `--{f}-on-subtle`, `--{f}-on-strong`
- `--neutral-bg`, `--neutral-fg`, `--neutral-muted`: slide background, body text, secondary text
- `--tone-text`, `--tone-subtle`, `--tone-on-subtle`, `--tone-strong`, `--tone-on-strong`: the same roles for the family set by the nearest `{f}`, `bg-{f}-*` or `text-{f}`
- `--code-bg`, `--code-fg`: code blocks (tinted from the surrounding text color by default)

## Presets

- `garrulous preset save <name>` saves a copy of `preset/` outside the deck. `garrulous init --preset <name>` creates a deck with it; without `--preset`, the one named `default` is used (built in unless you save your own).
- `garrulous preset apply <name>` replaces all of `preset/`. It refuses if the current `preset/` is not saved as a preset, unless given `--force`.
