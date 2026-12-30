<div align="center">

<img src="assets/icon/moonlit.png" alt="Moonlit icon" width="160" height="160">

# Moonlit

**A fast, native Markdown workspace for macOS.**

Write Markdown, sketch Excalidraw drawings, render Mermaid diagrams, and preview local HTML files in one GPU-accelerated app.

[![Release](https://img.shields.io/github/v/release/michaelmjhhhh/moonlit?style=for-the-badge&color=7638A4&label=release)](https://github.com/michaelmjhhhh/moonlit/releases/latest)
[![macOS 11+](https://img.shields.io/badge/macOS_11+-Apple_Silicon_%7C_Intel-1C1C1E?style=for-the-badge&logo=apple&logoColor=white)](#install)
[![Keystroke to frame](https://img.shields.io/badge/keystroke_→_frame-1.6_ms-16A34A?style=for-the-badge)](#performance)
<br>
[![Rust](https://img.shields.io/badge/Rust-1.99-CE422B?style=for-the-badge&logo=rust&logoColor=white)](rust-toolchain.toml)
[![GPUI](https://img.shields.io/badge/built_with-GPUI-084CCF?style=for-the-badge)](https://github.com/zed-industries/zed/tree/main/crates/gpui)
[![License](https://img.shields.io/badge/license-Apache--2.0-0EA5E9?style=for-the-badge)](Cargo.toml)

[Website](https://michaelmjhhhh.github.io/moonlit/index.html) · [**Download**](https://github.com/michaelmjhhhh/moonlit/releases/latest) · [Shortcuts](#keyboard-shortcuts) · [Build](#build-from-source) · [Changelog](CHANGELOG.md)

<img src="assets/moonlit-demo.png" width="100%" alt="Moonlit in Split view with the Field Notes sidebar, Blue Hour Markdown source, and a live preview of a lake illustration, exposure table, tip, and checklist.">

</div>

---

Moonlit is written in Rust on [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui), the Metal-backed UI framework behind Zed. Parsing and syntax highlighting run off the main thread, keeping editing responsive in documents tens of thousands of lines long.

On first launch, Moonlit opens two built-in guides side by side (reopen anytime from **Help**): [Markdown Basics](assets/guides/Markdown%20Basics.md) for formatting and [Using Moonlit](assets/guides/Using%20Moonlit.md) for slash commands, layouts, and navigation.

## Features

### Writing

- **Fast Markdown editor** with syntax highlighting, optional line numbers or Vim-style relative line numbers, and built-in **Vim mode** (<kbd>⌃</kbd> <kbd>⌘</kbd> <kbd>V</kbd>).
- **Slash commands.** Type `/` on an empty line to insert lists, checklists, code blocks, links, images, tables, or Excalidraw drawings — with inline arguments such as `/table 4x5`, `/drawing 480`, `/bullet 5`, and `/code rust`.
- **Smart lists and images.** Pressing Return continues bullets, numbers, and tasks; Tab and Shift+Tab adjust indentation. Pasting a screenshot or dropping an image saves it into a local `assets/` folder and links it at the cursor.
- **Find and replace** in a compact floating bar at the top right of the editor.
- **Markdown linting.** Flags spacing, heading, list, emphasis, table, and Chinese–English spacing issues inline. Press <kbd>⌥</kbd> <kbd>⇧</kbd> <kbd>F</kbd> to fix all issues in one undoable step, or enable fix-on-save. Configure per folder with `.neonlint.toml` — see [Linting](docs/linting.md).

### Preview, Diagrams & HTML

- **Three layouts:** Editor (<kbd>⌘</kbd> <kbd>1</kbd>), Split (<kbd>⌘</kbd> <kbd>2</kbd>), and Preview (<kbd>⌘</kbd> <kbd>3</kbd>). Split mode tracks the cursor in the preview; Editor mode centers text at a comfortable reading width.
- **Rich Markdown and Obsidian syntax:** headings, tables with alignment, footnotes, task lists, callouts (`> [!tip]`), `==highlights==`, YAML front matter as properties, and `[[wikilinks]]` that jump directly to linked notes.
- **Outline and `[TOC]`.** The Outline sidebar tracks the current section and jumps on click; `[TOC]` generates a table of contents in previews and exports, with `#anchor` and `[[Note#Heading]]` links.
- **Mermaid diagrams.** Fenced `mermaid` code blocks render natively as theme-aware diagrams in both live preview and exports.
- **Local HTML rendering.** Open `.html` or `.htm` files directly as rendered webpages via macOS WebKit (loading relative CSS, JS, and images inside the open folder), with <kbd>⌘</kbd> <kbd>1</kbd> / <kbd>⌘</kbd> <kbd>2</kbd> / <kbd>⌘</kbd> <kbd>3</kbd> for source, live split preview, and full preview.

### Drawings (Excalidraw)

- **Native `.excalidraw` canvas.** Open existing files or create new ones from Home, the sidebar, or **File → New Drawing…**, and save in place with <kbd>⌘</kbd> <kbd>S</kbd>.
- **Full sketching workflow.** Draw shapes, arrows that bind to shapes, sticky notes, frames, freehand strokes, and pasted/dropped images. Supports box and lasso selection, grouping, alignment, flipping, object snapping (<kbd>⌥</kbd> <kbd>S</kbd>), and grid (<kbd>⌘</kbd> <kbd>'</kbd>). See **Settings → Shortcuts → Drawing** for canvas keys.
- **Export a drawing.** Choose **… → Export** for PNG, SVG, HTML, PDF or Word. The export includes unsaved edits.
- **Embed in notes.** Add `![Sketch](assets/sketch.excalidraw)` (or `![Sketch|480](assets/sketch.excalidraw)` to set the preview and export width) on its own line, or insert with `/drawing` and `/drawing-link`. Click any embedded preview to open and edit the source drawing in a new tab. Unsupported element types or versions open read-only.

### Workspace, Git & Export

- **Quick Open and Switch Folder.** Press <kbd>⌘</kbd> <kbd>K</kbd> to jump to files (`>` for commands, `#` for headings, <kbd>⌘</kbd> <kbd>↩</kbd> to open beside). Press <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>P</kbd> to switch or pin recent folders, or open **Home** to browse folders with an optional privacy toggle for note previews.
- **Tabs, split panes, and folder sidebar.** Independent undo history and scroll position per tab, side-by-side panes (<kbd>⌘</kbd> <kbd>D</kbd>), layered macOS folder icons, Material file icons, and automatic session restore on launch.
- **Instant folder search.** Search across English and Chinese notes with case sensitivity, whole-word, and regex support — including unsaved edits.
- **Built-in Git.** Inspect word-level diffs since the last commit, stage, commit, and push from the sidebar, and view commit history as a branch graph.
- **Export and appearance.** Choose **File → Export** for standalone HTML, PDF or Word (`.docx`). Notes include local images, Mermaid diagrams and saved Excalidraw embeds. Diagrams work offline as vectors in HTML and PDF and high-resolution images in Word. Follows macOS Light and Dark appearance (or a fixed theme) with independent fonts and sizes for editor and preview.

## Install

1. Download the [latest release](https://github.com/michaelmjhhhh/moonlit/releases/latest): choose `-arm64.dmg` for Apple Silicon (M series) or `-x86_64.dmg` for Intel.
2. Open the disk image and drag **Moonlit** to **Applications**.

Requires macOS 11 or later. Builds are signed with an Apple Developer ID, notarized by Apple, and updated in place via signed Sparkle updates.

> **Upgrading from Neon:** Moonlit was previously named Neon. On first launch (when no Moonlit settings folder exists), Moonlit migrates settings, sessions, recent folders, and `lint.toml` automatically and continues reading `.neonlint.toml`. Existing Neon installations can also update via **Neon → Check for Updates…**.

<details>
<summary>Verify download provenance</summary>

```sh
gh attestation verify Moonlit-*-macos-$(uname -m).dmg --repo michaelmjhhhh/moonlit
```

</details>

## Keyboard shortcuts

| Files & Navigation | | View & Editing | |
| --- | --- | --- | --- |
| Quick Open (`>` commands, `#` headings) | <kbd>⌘</kbd> <kbd>K</kbd> | Editor / Split / Preview | <kbd>⌘</kbd> <kbd>1</kbd> <kbd>2</kbd> <kbd>3</kbd> |
| Switch Folder | <kbd>⇧</kbd> <kbd>⌘</kbd> <kbd>P</kbd> | Toggle sidebar | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>B</kbd> |
| New file / New tab | <kbd>⌘</kbd> <kbd>N</kbd> / <kbd>⌘</kbd> <kbd>T</kbd> | New pane right / left | <kbd>⌘</kbd> <kbd>D</kbd> / <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>D</kbd> |
| New folder | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>N</kbd> | Toggle line numbers | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>L</kbd> |
| Open file / Open folder | <kbd>⌘</kbd> <kbd>O</kbd> / <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>O</kbd> | Toggle Vim mode | <kbd>⌃</kbd> <kbd>⌘</kbd> <kbd>V</kbd> |
| Save / Save As | <kbd>⌘</kbd> <kbd>S</kbd> / <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>S</kbd> | Zoom in / out / reset | <kbd>⌘</kbd> <kbd>=</kbd> / <kbd>⌘</kbd> <kbd>-</kbd> / <kbd>⌘</kbd> <kbd>0</kbd> |
| Close tab / Close window | <kbd>⌘</kbd> <kbd>W</kbd> / <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>W</kbd> | Settings | <kbd>⌘</kbd> <kbd>,</kbd> |
| Back / forward in note history | <kbd>⌘</kbd> <kbd>[</kbd> / <kbd>⌘</kbd> <kbd>]</kbd> | Bold / Italic | <kbd>⌘</kbd> <kbd>B</kbd> / <kbd>⌘</kbd> <kbd>I</kbd> |
| Next / previous tab | <kbd>⌃</kbd> <kbd>Tab</kbd> / <kbd>⌃</kbd> <kbd>⇧</kbd> <kbd>Tab</kbd> | Find / Find and replace | <kbd>⌘</kbd> <kbd>F</kbd> / <kbd>⌥</kbd> <kbd>⌘</kbd> <kbd>F</kbd> |
| Files / Changes sidebar | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>E</kbd> / <kbd>⌃</kbd> <kbd>⇧</kbd> <kbd>G</kbd> | Indent / outdent list item | <kbd>Tab</kbd> / <kbd>⇧</kbd> <kbd>Tab</kbd> |
| Search in folder / Outline | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>F</kbd> / <kbd>⌃</kbd> <kbd>⌘</kbd> <kbd>1</kbd> | Fix lint issues | <kbd>⌥</kbd> <kbd>⇧</kbd> <kbd>F</kbd> |

Open **Settings → Shortcuts** (<kbd>⌘</kbd> <kbd>,</kbd>) for the complete list, including Drawing, Vim, Preview scrolling, and Switch Folder keys.

## Performance

Keystrokes are drawn and submitted immediately rather than waiting for the next display refresh. Syntax highlighting reparses on background threads, and only the editor redraws while typing.

Measured on an 8,600-line document on a 60 Hz display:

| Metric | Mean | p99 |
| --- | ---: | ---: |
| Keystroke → frame submitted | 1.6 ms | 5.2 ms |
| Keystroke → first display refresh | 10.5 ms | 17.9 ms |

Reproduce with the Moonlit window in front:

```sh
script/latency-bench my-run 3    # writes JSON reports to output/latency/
```

See [Memory benchmark](docs/memory-benchmark.md) for memory measurements.

## Build from source

Requires macOS, Xcode with the Metal toolchain, and [rustup](https://rustup.rs) (toolchain pinned in [`rust-toolchain.toml`](rust-toolchain.toml)).

```sh
cargo run --release              # build and launch (without Sparkle updater)
cargo test --workspace           # run workspace tests
script/bundle-mac --native       # build dist/Moonlit.app, .dmg, and .zip for this Mac
script/bundle-mac                # build separate Apple Silicon and Intel DMGs and ZIPs
```

If the Metal compiler is missing, install it with `xcodebuild -downloadComponent MetalToolchain`.

`script/bundle-mac` embeds Sparkle, and `script/appcast` signs both ZIP archives and generates the update feed. Patched GPUI crates live under `patches/`; see [Maintaining GPUI patches](patches/gpui-series/README.md).

### Workspace crates

| Crate | Purpose |
| --- | --- |
| `crates/moonlit` | App entry point, macOS menus, and windows |
| `crates/workspace` | Editor, tabs, split panes, HTML WebView, sidebar, Git, and file handling |
| `crates/board` | Native Excalidraw model, file format, and canvas renderer |
| `crates/markdown` | Markdown parser producing blocks with source ranges |
| `crates/markdown_preview` | Virtualized, incrementally updated Markdown preview |
| `crates/mermaid` | Theme-aware Mermaid diagram rendering |
| `crates/lint` | Markdown and CJK spacing linter with auto-fix |
| `crates/export` | Standalone HTML, PDF, and Word (`.docx`) export |

## License

Licensed under [Apache-2.0](Cargo.toml). The drawing engine adapts [s1dashu’s Quiet MD](https://github.com/s1dashu/quiet-md) Rust port of [Excalidraw](https://github.com/excalidraw/excalidraw). See [MIT notices and credits](patches/quiet-board/NOTICE.md), [font licenses](patches/quiet-board/OFL.txt), and [file icon credits](crates/workspace/assets/file_icons/NOTICE.md).
