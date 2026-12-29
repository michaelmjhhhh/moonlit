<div align="center">

<img src="assets/icon/moonlit.png" alt="Moonlit icon" width="160" height="160">

# Moonlit

**A fast, native Markdown editor for macOS.**

Write on the left, read on the right, or go full screen with nothing but the text.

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

Moonlit is built on [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui), the GPU-accelerated UI framework behind the Zed editor. It draws with Metal, parses off the main thread, and stays responsive in files tens of thousands of lines long.

Two guides open side by side in the tab bar on first launch. Reopen either from **Help**. [Markdown Basics](assets/guides/Markdown%20Basics.md) teaches formatting. [Using Moonlit](assets/guides/Using%20Moonlit.md) covers slash commands, views, and files.

## Features

**Drawings**

- Open an `.excalidraw` file or choose **New Whiteboard…** on Home, in the folder sidebar or from the **File** menu. Press **⌘S** to save in place. Drag in an image or paste a screenshot. Choose **… → Export** for PNG, SVG, HTML, PDF or Word. The export includes unsaved edits.
- Press **Q** to keep drawing with the same tool. Hold **Shift** for a square, circle or constrained line. Click to place line or arrow points, then double-click or press **Enter** to finish. Drag an arrow endpoint onto a shape to connect it.
- Press **N** to add a sticky note or double-click a shape to edit its label. **Enter** starts a new line. **⌘Enter** or **Esc** finishes editing.
- With **Select (V)**, drag from empty space to draw a selection box. **Option**-drag from empty space to lasso, or from a shape to duplicate it. Hold **Shift** to extend the selection. Drag handles to resize or rotate.
- Right-click to group, arrange, align or flip objects. Use the palette to change styles. Press **Option+S** for object snapping or **⌘'** for the grid. Hold **⌘** during a drag to temporarily toggle snapping.
- Hold **Space** and drag to pan. Press **Shift+1** to fit the drawing, **Shift+2** to zoom to a selection or **⌘0** for 100%. See **Settings → Shortcuts → Drawing** for more keys.
- Put `![Sketch](assets/sketch.excalidraw)` on its own line in a note. Use `![Sketch|480](assets/sketch.excalidraw)` for a 480 px width in the preview and exports, subject to the available space. Click the preview to edit the original in a new tab. Use `[Sketch](assets/sketch.excalidraw)` for a plain link.
- Drawings with unsupported element types or versions open read-only. Some elements may be missing from the preview.

**Writing**

- **Markdown highlighting** in the editor, with line numbers you can hide or count from the cursor, as Vim's `relativenumber`.
- **Lists that continue themselves.** Enter starts the next bullet, number or task; Tab and Shift+Tab indent and outdent the item.
- **Slash commands.** Type `/` on an empty line to insert a list, task list, code block, link, image, Excalidraw drawing or table. Add a size, width or language: `/table 4x5`, `/drawing 480`, `/bullet 5`, `/code rust`.
- **Paste or drop images.** A pasted screenshot, or a file pasted or dropped from Finder, is saved in an `assets` folder beside the note and linked at the cursor.
- **Find and replace** in a compact bar at the editor's corner.
- **Linting.** Rules for spacing, headings, lists, emphasis, tables and Chinese–English spacing mark issues in the editor; <kbd>⌥</kbd> <kbd>⇧</kbd> <kbd>F</kbd> fixes them in one undoable step, and saving can fix spacing. A `.neonlint.toml` sets the rules for a folder and everything in it. See [Linting](docs/linting.md).

**Reading**

- **Live preview** in the system font of headings, links, nested and numbered lists, task lists, block quotes, code, tables with alignment, images and footnotes.
- **Outline and table of contents.** The sidebar lists the document's headings and lights the section you are in; click one to go there. Write `[TOC]` for a table of contents in the preview and the exports, and link to any heading with `#anchor` or `[[Note#Heading]]`.
- **Obsidian-style notes:** callouts (`> [!tip]`), `==highlights==`, front matter as properties, and `[[wikilinks]]` that open the linked note in Moonlit.
- **Three layouts:** Editor, Split and Preview. In Split, the preview follows the cursor; in Editor, the text sits in a centered column of readable width.

**Files**

- **Quick Open** (⌘ K) searches filenames and paths in the current folder. Type `>` for commands or `#` for headings. Press ⌘ Enter to open a file beside the current one.
- **Tabs**, each with its own edits, undo history and scroll position.
- **Folder sidebar** for nested Markdown files, with new file and new folder.
- **Search the folder** from the sidebar, with match case, whole word and regular expressions. Unsaved edits are searched as they read, in English and Chinese.
- **Git** for a folder in a Git repository: see what changed since the last commit, word by word, then stage, commit and push from the sidebar, and browse the history as a branch graph.
- **Picks up where you left off:** Moonlit reopens the last folder and file at launch.
- **File → Export** saves HTML, PDF or Word (`.docx`) with local images, fenced `mermaid` diagrams and saved local `.excalidraw` drawings embedded. Diagrams work offline as vector graphics in HTML and PDF and high-resolution pictures in Word.

**Look**

- Light and dark themes that follow the system, or a fixed choice in Settings.
- Separate fonts and sizes for the editor and the preview, remembered between launches.

## Install

Moonlit was previously called Neon. On first launch, if no Moonlit settings directory exists, Moonlit moves settings, sessions, recent folders and `lint.toml` from Neon's settings directory to its own; it supports existing `.neonlint.toml` files.

1. Open the [latest release](https://github.com/michaelmjhhhh/moonlit/releases/latest). Choose `-arm64.dmg` for Apple Silicon (M series) or `-x86_64.dmg` for Intel. Check **Apple menu › About This Mac** if unsure.
2. Open it and drag **Moonlit** to Applications.

The published app runs natively on Apple Silicon and Intel with macOS 11 or later. It is signed with an Apple Developer ID and notarized by Apple.

Existing Neon users can keep their installation and use **Neon › Check for Updates…**. The app verifies signed updates before installation.

<details>
<summary>Verify a download</summary>

Run this command to verify the release provenance.

```sh
gh attestation verify Moonlit-*-macos-$(uname -m).dmg --repo michaelmjhhhh/moonlit
```

</details>

## Keyboard shortcuts

| Files | | View | |
| --- | --- | --- | --- |
| New file | <kbd>⌘</kbd> <kbd>N</kbd> | Editor / Split / Preview | <kbd>⌘</kbd> <kbd>1</kbd> <kbd>2</kbd> <kbd>3</kbd> |
| New tab | <kbd>⌘</kbd> <kbd>T</kbd> | Toggle sidebar | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>B</kbd> |
| New folder | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>N</kbd> | Toggle line numbers | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>L</kbd> |
| Open file | <kbd>⌘</kbd> <kbd>O</kbd> | Settings | <kbd>⌘</kbd> <kbd>,</kbd> |
| Open folder | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>O</kbd> | Bigger / smaller / default text | <kbd>⌘</kbd> <kbd>=</kbd> / <kbd>⌘</kbd> <kbd>-</kbd> / <kbd>⌘</kbd> <kbd>0</kbd> |
| Save | <kbd>⌘</kbd> <kbd>S</kbd> | **Editing** | |
| Save As | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>S</kbd> | Bold / Italic | <kbd>⌘</kbd> <kbd>B</kbd> / <kbd>⌘</kbd> <kbd>I</kbd> |
| Back / forward in note history | <kbd>⌘</kbd> <kbd>[</kbd> / <kbd>⌘</kbd> <kbd>]</kbd> | | |
| Next / previous tab | <kbd>⌃</kbd> <kbd>Tab</kbd> / <kbd>⌃</kbd> <kbd>⇧</kbd> <kbd>Tab</kbd> | Find | <kbd>⌘</kbd> <kbd>F</kbd> |
| Close tab | <kbd>⌘</kbd> <kbd>W</kbd> | Find and replace | <kbd>⌥</kbd> <kbd>⌘</kbd> <kbd>F</kbd> |
| Close window | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>W</kbd> | Indent / outdent list item | <kbd>Tab</kbd> / <kbd>⇧</kbd> <kbd>Tab</kbd> |
| Files / Changes in sidebar | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>E</kbd> / <kbd>⌃</kbd> <kbd>⇧</kbd> <kbd>G</kbd> | Fix lint issues | <kbd>⌥</kbd> <kbd>⇧</kbd> <kbd>F</kbd> |
| Search in folder | <kbd>⌘</kbd> <kbd>⇧</kbd> <kbd>F</kbd> | | |
| Outline in sidebar | <kbd>⌃</kbd> <kbd>⌘</kbd> <kbd>1</kbd> | | |
| Commit, in the message | <kbd>⌘</kbd> <kbd>↩</kbd> | | |

<kbd>⌘</kbd> <kbd>}</kbd> and <kbd>⌘</kbd> <kbd>{</kbd> also switch tabs. In the search field, <kbd>↩</kbd> or <kbd>↓</kbd> opens the next match and <kbd>⇧</kbd> <kbd>↩</kbd> or <kbd>↑</kbd> the previous one. In the preview, <kbd>Space</kbd> and <kbd>⇧</kbd> <kbd>Space</kbd> page down and up, and <kbd>⌘</kbd> <kbd>↑</kbd> <kbd>↓</kbd> jump to the top and bottom.

## Performance

Each keystroke is drawn and submitted as soon as it is handled, instead of waiting for the next display refresh. Syntax highlighting reparses in the background, and only the editor redraws while you type.

Measured in an 8,600-line document on a 60 Hz display:

| | Mean | p99 |
| --- | ---: | ---: |
| Keystroke → frame submitted | 1.6 ms | 5.2 ms |
| Keystroke → first refresh it can appear on | 10.5 ms | 17.9 ms |

To reproduce, keep the Moonlit window in front and run:

```sh
script/latency-bench my-run 3    # JSON reports go to output/latency/
```

Memory use is covered by a separate [memory benchmark](docs/memory-benchmark.md).

## Build from source

Requires macOS, Xcode with the Metal toolchain, and [rustup](https://rustup.rs). The Rust version is pinned in `rust-toolchain.toml`.

```sh
cargo run --release              # build and launch
cargo test --workspace           # run the tests
script/bundle-mac --native       # package dist/Moonlit.app, .dmg and .zip for this Mac
script/bundle-mac                # separate Apple Silicon and Intel DMGs and ZIPs
```

`cargo run` omits the updater. `script/bundle-mac` embeds Sparkle, and `script/appcast` signs both ZIPs from the two-architecture build and writes one update feed. Keep the original bundle ID and signing keys for compatibility with Neon installations.

The patched GPUI sources are checked in. See [Maintaining GPUI patches](patches/gpui-series/README.md) to change or upgrade them.

If the Metal compiler is missing, run `xcodebuild -downloadComponent MetalToolchain`.

| Crate | Purpose |
| --- | --- |
| `crates/moonlit` | App entry point, menus and windows |
| `crates/workspace` | Document window: editor, tabs, sidebar, status bar, file handling |
| `crates/board` | Drawing model, Excalidraw file handling and rendering |
| `crates/markdown_preview` | Virtualized, incrementally updated preview |
| `crates/markdown` | Markdown parsing into blocks, with source ranges |
| `crates/export` | HTML, PDF and Word export |

## License

[Apache-2.0](Cargo.toml). The drawing engine adapts [s1dashu’s Quiet MD](https://github.com/s1dashu/quiet-md) Rust port of [Excalidraw](https://github.com/excalidraw/excalidraw). See the [MIT notices and credits](patches/quiet-board/NOTICE.md), [font licenses](patches/quiet-board/OFL.txt), and [file icon credits](crates/workspace/assets/file_icons/NOTICE.md).
