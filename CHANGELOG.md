# Changelog

All notable changes to Moonlit are recorded here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

How to use it:

- Add each user-visible change under **Unreleased** as you make it, in the
  group it belongs to. Leave out groups with nothing in them.
- Write for people using Moonlit: say what changed for them, not how the code
  changed. One line per change, starting with a verb or the feature's name.
  Keep each entry on a single line: GitHub shows line breaks in release
  notes as they are.
- To release, rename **Unreleased** to `[x.y.z] - YYYY-MM-DD`, start a new
  empty **Unreleased** above it, and set the same version in `Cargo.toml`.
  Run `cargo metadata --format-version 1 > /dev/null` to refresh `Cargo.lock`,
  then commit the changes and push the tag `vx.y.z`.
  The release workflow publishes that section as the
  GitHub release notes and refuses to release a version that has no section.

Groups, in this order:

- **Highlights** (optional) for up to three short, plain-language bullets shown
  in Settings → Updates. Without this group, Moonlit selects from the other groups.
- **Added** for new features.
- **Changed** for changes to existing behavior.
- **Deprecated** for features that will be removed.
- **Removed** for features that are gone.
- **Fixed** for bug fixes.
- **Performance** for speed and memory improvements.
- **Security** for vulnerabilities.

## [Unreleased]

### Changed

- Simplify the title-bar view mode switcher into a flat, trackless icon group aligned evenly with the top-right window corner.
- Drag a file or tab to the top, bottom, left or right of the editor to split documents. Drag either label to rearrange the pair.
- Close either document from its tab label or pane header. Use Close Both Panes in the tab menu to close the pair.

### Fixed

- Keep split drop targets aligned with resized panes and let middle-click close a document anywhere on its tab, including the padding.

### Performance

- Update the Markdown preview smoothly on every keystroke in Split view instead of batching updates in 200 ms chunks, keeping typing responsive even in large documents.

## [0.41.0] - 2026-12-30

### Highlights

- Export Markdown notes with Mermaid diagrams and Excalidraw drawings to HTML, PDF or Word.
- Export the current Excalidraw drawing, including unsaved edits, to HTML, PDF or Word.
- Browse slash commands in a redesigned menu with grouped actions and template previews.

### Added

- Export Mermaid diagrams with local images and embedded Excalidraw drawings in Markdown notes to HTML, PDF and Word. If a diagram cannot be rendered, Moonlit warns you and keeps its source or a placeholder.
- Export the current Excalidraw drawing, including unsaved edits, to HTML, PDF or Word from **File → Export** or **… → Export**. These exports omit pixels outside image crops, rounded corners and frames.

### Changed

- Simplify discard, delete, file conflict and New Folder dialogs with compact right-aligned actions and soften shadows on floating panels.
- Rewrite the README to organize features, shortcuts, and workspace crates around Moonlit's current capabilities.
- Update the website branding and Open Graph image to reflect Moonlit as a Markdown workspace.
- Redesign the landing page with a dark, interactive moonlight spotlight over the moonrise artwork, hover-expanding capability icons, and a dark-glass interactive demo modal.
- Refine the `/` slash command menu with native UI typography, aligned semantic icons and trailing monospace commands, a grouped layout, shortcut footer hints, and a recessed template preview card.
- Refine Markdown preview inline code to match the selected preview font with neutral ink, softer rounded chips, a subtle hairline rim, and collision-free CJK/punctuation padding.

### Fixed

- Open the folder actions menu (including Remove from Recent) when clicking the ellipsis button on Home folder cards.

### Performance

- Keep HTML and PDF exports smaller by reusing repeated pictures with the same crop and clipping in each drawing.

## [0.40.0] - 2026-12-30

### Highlights

- Open local `.html` and `.htm` files directly as rendered webpages, with ⌘1, ⌘2 and ⌘3 to switch between source, live split preview and preview.
- Cache release notes on disk per Moonlit version so Settings → Updates only fetches from GitHub after an update.
- Unify Excalidraw terminology to "Drawing" across Home, the File menu, the folder sidebar and Quick Open.

### Added

- Open local `.html` and `.htm` files directly as rendered webpages via macOS WebKit, with ⌘1, ⌘2 and ⌘3 to switch between HTML source, live split preview and full preview.

### Changed

- Cache release notes on disk per Moonlit version so Settings → Updates only fetches from GitHub after an update.
- Unify Excalidraw terminology to "Drawing" across Home, the File menu, the folder sidebar, and Quick Open (whiteboard search keywords remain supported).

## [0.39.0] - 2026-12-29

### Highlights

- Insert embedded Excalidraw previews or clickable links with `/drawing` and `/drawing-link`.
- Browse files with layered macOS folder icons and distinct Material file icons.
- Refined Quick Open, Switch Folder, Find bar, floating dialogs, and streamlined workspace chrome.

### Added

- Insert embedded Excalidraw previews or clickable drawing links with `/drawing`, `/drawing 480`, and `/drawing-link` (also matched by `/excalidraw`, `/diagram`, and `/whiteboard`).

### Changed

- Refine Quick Open (⌘K), Switch Folder (⇧⌘P), Find and Replace, and floating confirmation/creation dialogs with unified elevated surfaces, smooth FadeSlide motion, file and semantic command icons, primary match highlights, recessed shortcut footers, and tinted alert icon badges.
- Replace the file tree and Git Changes icons with layered macOS-style folder icons (including `assets`, `images`, `docs`, `archive`, and `templates` folders) and distinct Material file icons for Markdown, `README`, `CHANGELOG`, `.excalidraw`, images, SVG, PDF, audio, video, Word, spreadsheets, and slides.
- Separate alternative shortcuts in Settings with a slash.
- Simplify Settings copy and group related Editor toggles into Display, Editing, and Files cards.
- Open Home full-bleed without repeating the folder list in the sidebar, remove duplicate empty-state actions, and simplify Home folder card hover buttons.
- Streamline the title bar and Files sidebar menu by removing unused Save and layout placeholders and duplicate folder actions.
- Group whiteboard toolbar buttons with dividers, show Delete only when shapes are selected, and organize the style panel with segmented controls.
- Simplify the document scroll indicator, show the Diff footer only for unsaved files, remove redundant Folder Search chrome, and unify Quick Open and Switch Folder footer hints.

## [0.38.0] - 2026-12-28

### Highlights

- Create, edit, embed and export `.excalidraw` whiteboards directly in Moonlit.
- Hide note titles and excerpts on Home folder cards with the eye toggle beside Folders.
- Render inline `<br>` tags as line breaks in previews and exports.

### Added

- Click the eye beside Folders on Home to hide note titles and excerpts while keeping folders visible. Moonlit warns you if it can’t save this choice.
- Choose New Whiteboard on Home, in the folder sidebar or from the File menu to create an `.excalidraw` file. Press ⌘S to save changes in place.
- Select shapes with a box or lasso, then move, resize, rotate, copy, group, lock or align them together.
- Connect shapes with arrows that follow them, double-click to edit labels and use the palette to change colors, lines and fills.
- Add sticky notes, frames and images, erase objects and export drawings as PNG or SVG.
- Hold Space to pan. Option-drag a shape to duplicate it or empty space to lasso objects.
- Press Q to keep a tool active, click to add points to a line and press Enter to finish.
- Snap to nearby objects or a grid, copy styles and flip selections. Find drawing keys in Settings → Shortcuts.
- Embed a drawing with `![Sketch](sketch.excalidraw)`, set its width with `![Sketch|480](sketch.excalidraw)` and click the preview to edit the original.
- Drag a drawing into a note to reference the original file, including drawings outside the current folder.

### Changed

- Open drawing styles with the palette button. The panel stays closed when you select or move shapes.
- Edit labels directly on the canvas, drag to set text width and use Tab or Shift+Tab to adjust indentation.

### Fixed

- Render inline `<br>`, `<br/>` and `<br />` as line breaks in previews and exports, including table cells.
- Keep unfinished labels and multi-point lines when another file starts loading.
- Count whiteboards on Home folder cards and show a clear message when a new file name is already in use.
- Keep shortcuts from changing a drawing while its menu is open.
- Restore drawing zoom and font size shortcuts on Mac keyboards that send punctuation when Shift is held.
- Keep both the new image and your text when an image finishes loading while you edit a label.
- Undo a drawing reload to recover unsaved changes, including images, after choosing the file’s version.
- Keep imported shapes in place after reopening, preserve grid settings and respect photo orientation.
- Keep pasted images after reopening a drawing and let active drags finish before inserting images.
- Include unfinished lines and arrows when exporting PNG or SVG.
- Rewrap arrow labels and preview attached connectors while dragging frames.
- Remove faint gray lines that appeared behind shapes while dragging them.
- Skip shapes that collapse to a point when snapped to the grid.
- Refresh only the drawings that changed in Markdown previews.
- Keep text visible in imported SVGs and include bundled drawing fonts in SVG exports.
- Protect existing exports when Moonlit adds a filename extension.

### Performance

- Keep shapes and their labels under the pointer when dragging, even with arrows attached.

## [0.37.0] - 2026-12-26

### Highlights

- Read what’s new in the last three releases without leaving Settings.
- See each key in a shortcut separately, including a clearer Esc label.
- Return to the last note you opened when switching folders.

### Added

- Open Markdown Basics and Using Moonlit in two tabs in the same window on first launch. Reopen either guide from Help.
- Go back with ⌘[ and forward with ⌘] through the notes you visited in this window. Use Tab and Shift+Tab to indent and outdent lists.
- Fetch recent release notes from GitHub in Settings → Updates and reuse them for 10 minutes.
- Add a screenshot of Moonlit’s Split view to the README.

### Changed

- Spot the active tab by its curved outline and scan short titles in evenly sized tabs.
- Show each key in Settings shortcuts separately and label the Escape key as Esc.

### Fixed

- Keep the file you select while a folder is loading.
- Restore the last file viewed in a folder even when reselecting the current folder or switching to a nested folder.

## [0.36.3] - 2026-12-26

### Changed

- Download a smaller macOS build for Apple Silicon (arm64) or Intel (x86_64). Automatic updates select the matching build.
- Reproduce local GPUI changes from pinned releases and update individual patches without changing the normal build.

### Fixed

- Show bold, italic and combined emphasis in the macOS preview when the font uses the same face for regular and styled text, including Weibei and Xingkai.
- Use a system fallback for blank Chinese characters in fonts such as BM Kirang Haerang.
- Soften search and commit fields, highlight inline rename, and remove idle button outlines in the translucent macOS sidebar.

## [0.36.2] - 2026-12-25

### Performance

- Cut idle CPU, wakeups, and battery use by stopping macOS display-link ticks when nothing is changing, replacing background scroll and outline polling with event-driven updates, and pausing cursor blinking when windows are inactive, hidden, or left idle.

## [0.36.1] - 2026-12-25

### Changed

- Soften the movement of file tabs when opening or closing the sidebar.
- Use quiet borderless ghost buttons for the Home header's New Note and Open Folder actions.
- Replace the resting sidebar/canvas blur shadow with a crisp hairline edge in light and dark mode (keeping dynamic shadow only while sliding).

### Fixed

- Keep the Git commit box translucent with the macOS sidebar outside full screen in both light and dark mode.
- Keep long diffs scrollable in Changes and History when first opened and after resizing the window.
- Keep the macOS window control buttons aligned with the title bar and steady when entering or exiting full screen.

## [0.36.0] - 2026-12-25

### Added

- Reopen the most recently closed file tab with `⇧⌘T` (or File > Reopen Closed Tab) and manage tabs from a tab right-click menu (Close Other Tabs, Close Tabs to the Right, Copy Path, Reveal in Finder).

### Changed

- Keep single-tab headers quiet without a filled pill background until hovered or joined by additional tabs.
- Refine Markdown preview typography and block rhythm: wider reading measure, looser line height, clearer heading spacing, rimmed inline code chips, headerless code blocks when no language is set, pill-bar blockquotes, rounded-square purple task checkboxes, and tabular right-aligned table cells.
- Use a sunken translucent sidebar beside a full-bleed document, Home, and Settings canvas separated by a subtle edge shadow instead of an inset bordered card.
- Refine light and dark neutral surface colors while preserving Moonlit's purple accent, increase sidebar row height and spacing, replace double-bordered overlay edges with a hairline ring shadow, and quiet the editor status bar.

## [0.35.0] - 2026-12-25

### Added

- Show a toggleable Home view (`⌘⇧H` or the title bar Home button) with glass folder cards displaying each recent folder's latest note title, excerpt, and note count whenever no folder or file is open.

### Changed

- Use the system sans-serif font as the default preview font and the system monospace font (SF Mono on macOS) as the default editor and code font.
- Move the Settings button into the leading title bar controls next to the sidebar and Home toggles.
- Closing the last open tab now returns to Home instead of closing the window.

### Removed

- Remove the bottom note count footer from the file tree sidebar.

### Fixed

- Stop rapid clicks on title bar buttons from triggering the window title bar double-click zoom action.

## [0.34.2] - 2026-12-24

### Fixed

- Render italic text slanted for Chinese and other fonts without a native italic face.

### Performance

- Reduce memory usage after closing or replacing large notes and images.
- Reduce peak memory when opening notes with large images.
- Speed up text shaping when opening, scrolling, and reflowing long notes, especially mixed Chinese and English text.

## [0.34.1] - 2026-12-24

### Changed

- Stop highlighting the site demo window when it is clicked.

### Fixed

- Prevent a crash on launch when macOS delivers a reopen event before initialization finishes.

### Performance

- Open, resize, scroll, and edit long notes faster by caching soft-wrap measurements, skipping unnecessary shaping and layout rescans, and avoiding redundant redraws in the editor and preview.
- Render Mermaid diagrams faster with direct text shaping, cached diagram themes and label widths, and cancellation of superseded renders.
- Speed up folder search, Find, and Vim search with zero-copy buffer scanning, SIMD case-insensitive matching, cached file lists, and incremental result updates.
- Save existing notes without re-scanning the open folder, and switch between Git diffs and commits without copying diffs on every frame or re-running `git show` for recently viewed commits.
- Speed up word counting, lint fixing, and HTML, PDF, and Word exports while compiling hot editor, rendering, and layout crates at full optimization in release builds.

## [0.34.0] - 2026-12-22

### Added

- Switch between light and dark mode from the ⌘ K command palette with `Switch to Light Mode` / `Switch to Dark Mode`.
- Render `mermaid` fenced code blocks as themed diagrams in the Markdown preview with horizontal scrolling and Ctrl/Cmd-scroll zoom.
- Automatically open or switch to the last file you viewed when switching between folders.

### Changed

- Set the whole site demo in Newsreader, including the editor, preview, and sidebar.
- Match the site demo's callouts to the app: rounded tinted cards with an icon, a semibold title, and a status color for each callout type.

### Fixed

- Split the GitHub Pages workflow into separate package and deploy jobs so deployment does not race artifact indexing.

## [0.33.0] - 2026-12-22

### Added

- Check for updates, view the current version and release notes, and toggle automatic update checks and downloads in Settings under Updates, or run `Check for Updates…` from the ⌘ K command palette.
- Click a task checkbox in the preview to toggle it in the Markdown source.

### Changed

- Store settings, sessions, recent folders and `lint.toml` in Moonlit's settings folder (`~/Library/Application Support/Moonlit`, or `~/.config/moonlit` on Linux), and move existing files from Neon's folder on first launch.

## [0.32.0] - 2026-12-20

### Added

- Press ⌘ K to open recent files, search Markdown files by name or path, run common commands with `>`, or jump to headings with `#`. Press ⌘ Enter to open a file beside the current note.

### Changed

- Try Moonlit in a refreshed web demo and check off tasks in the preview to update the Markdown.

### Fixed

- Clear the purple focus outline after mouse interactions in Settings and the Find bar while keeping it visible for keyboard navigation.
- Show the first window without waiting for slow file or folder checks when opening Moonlit or restoring a session.
- Stop automatically focusing the search field when opening Shortcuts in Settings.

## [0.31.0] - 2026-12-19

### Added

- Paste an HTTP or HTTPS URL over selected text to turn it into a Markdown link.
- Leave the commit message blank to use the staged file’s name or the number of staged files as the commit summary.

### Fixed

- Wrap the commit message hint in narrow sidebars.
- Keep the selected folder search match highlighted in the editor when focus moves to the sidebar.

## [0.30.0] - 2026-12-18

### Changed

- Remove unnecessary code comments across the repository, replace explanatory comments with clearer types and constants, and enforce comment rules with `script/lint-comments` in CI.

### Fixed

- Prevent descenders on document tab titles from being clipped at the bottom.

## [0.29.0] - 2026-12-18

### Changed

- Refine the sidebar toggle animation with a snappier asymmetric spring, subtle sheet-over-sidebar parallax and edge shadow, smoothstep fading, and continuous tab-strip motion.
- Group the Editor, Split, and Preview buttons in the title bar inside a compact segmented control, center the bar vertically, and align Settings with the document sheet's right edge.

### Removed

- Remove Zen Mode, including its title bar button, View menu item, and keyboard shortcuts.

## [0.28.0] - 2026-12-18

### Changed

- Neon is now Moonlit. Your settings, recent folders, lint rules, and automatic updates carry over.
- Use a pixel-art moonrise icon and matching violet accents for app controls, website buttons, and link previews.
- Try three editable notes on the Moonlit homepage, with live mobile previews and light or dark colors that follow your system.
- Polish Switch Folder with inline muted paths that collapse deep folders on segment boundaries, clearer primary and secondary shortcut keycaps in the footer, an Open folder action in empty states, and crisper dialog framing over the editor backdrop.

## [0.27.3] - 2026-12-17

### Changed

- Update the app icon, website branding, favicons, and social preview with an upright vermilion glass “N” on a dark background.

### Fixed

- Replace the light-theme active tab's clipped drop shadow and white card fill with a quiet translucent tint matching dark mode and the title bar controls.

## [0.27.2] - 2026-12-17

### Changed

- Scale the Settings column, padding, choice-card thumbnails, font pickers, and vertical rhythm smoothly with window size while matching Settings typography and row heights to the desktop sidebar.

## [0.27.1] - 2026-12-17

### Changed

- Left-align Settings sections with consistent bottom scroll padding, raise contrast on choice cards and shortcut keycaps, remove dense row dividers in Shortcuts, show an explicit default-app status and clearer Editor descriptions, align Typography previews and outline Reset buttons, and show centered empty states with cleaner spacing in the folder Search sidebar.
- Parallelize the macOS release workflow across test, Apple Silicon and Intel build jobs, skip redundant unsigned packaging, disable dependency optimization during CI tests and warm Rust dependency caches on `main`.

## [0.27.0] - 2026-12-16

### Changed

- Narrow the contrast between the sidebar and the document sheet in light and dark themes, soften sheet borders, and use an opaque window surface in dark mode.
- Quiet read-only task markers in the Markdown preview, render code-block language labels in the UI font with balanced padding, and strengthen table header weight.
- Keep all sidebar view buttons in one compact row, label the folder note count and status bar scroll progress, and mute sidebar file-type icon colors to stay within the graphite palette.
- Deepen the light theme accent for accessible primary button contrast, align slash-menu and Settings navigation highlights with the theme palette, separate inactive tabs with hairlines while hiding `.md` extensions to match the sidebar, and group related Editor settings rows inside shared cards.

### Performance

- Open the first window faster by precompiling Metal shaders and deferring work such as update checks. In Apple Silicon launch tests, opening a note took 163 ms, down from 231 ms.
- Reduce the Apple Silicon release binary from 27.5 MiB to 20.1 MiB by optimizing most crates for size.

## [0.26.0] - 2026-12-16

### Added

- Copy code from the Markdown preview beside its language label, even for short snippets.

### Changed

- Keep the Settings section title and shortcut filter visible while you scroll, and focus the filter when you select or reopen Shortcuts.
- Let folder search hints and errors wrap, align results with the file tree, and show the close shortcut in Find.
- Keep the destination visible when a new folder name is invalid, and use the sidebar selection highlight in the slash menu.
- Give the Markdown preview more room beside the editor in Split, with narrower margins and less space above the first line.
- Show which files have unsaved changes when you hover over a tab, including both sides of a split tab.
- Separate Git views from Files, Outline and Search in the sidebar and leave more room for nested file names.
- Refine heading spacing, line height, list indentation and code blocks in the preview, and scale the reading column with your preview font.
- Distinguish notes, folders, images, PDFs and media by their icons in the sidebar.
- Make sidebar navigation, file names, tabs and status bars more compact while keeping document text at your chosen size.
- Align the first tab with the document edge when the sidebar is open and fit more short tabs in the title bar.
- Keep tabs, the sidebar toggle and view controls in one title bar that stays put when you edit or save, with Done in the same bar in Settings.
- Lighten window borders and distinguish the selected note from hovered rows, with subtle translucency in dark mode on macOS.
- Footnotes in the preview read as in a book: references are superscript numbers (¹ ²) instead of `[label]`, counted in the order notes first appear, as in the HTML and PDF exports, and the notes are set smaller and closer, under a short rule, each number in a column of its own.
- Word export numbers footnotes the same way, in place of `[label]`.
- The sidebar's folder name, Outline headings and Settings sections start on the same line as the other sidebar views, and Settings keeps the sidebar's width, so the page no longer shifts as it opens.
- The status bar's percentage and the number beside the folder's name say what they count when you point at them.
- Folder search, before you type, names what it searches: every Markdown file in this folder.
- A heading's anchor and its name in the Outline leave out its footnote references, so `## Intro[^1]` links as `#intro` and the link holds when notes are added above it.

### Fixed

- Vim keys: dragging a selection past the bottom or top of the editor scrolls smoothly again, instead of flickering back to where the drag started and getting stuck.
- HTML and PDF export: a footnote reference written in another case than its note, such as `[^Note]` for `[^note]:`, now shares the note's number and links to it.

### Performance

- The preview parses each edit slightly faster: about 4% on a 12,000-line note.
- Fix Lint Issues runs about 2x faster across all rules on a 12,000-line note (about 12.9 ms instead of 27.2 ms).
- Typing in large notes with many code blocks no longer stalls syntax highlighting on the UI thread; background reparses now update the syntax tree incrementally and keep the editor responsive.
- The status bar word count updates incrementally from only the edited lines instead of recounting the whole note on every edit.
- The Outline sidebar and in-document heading jumps reuse the active preview's parsed headings instead of parsing the note a second time.
- Folder search and folder scanning do less work per file, skip copying unsaved buffers on the UI thread while typing, and use SIMD matching for case-sensitive plain-text queries.
- The preview updates edited sections incrementally instead of reparsing and recoloring the whole note, cutting edit parse time on a 12,000-line note from about 2.0 ms to 0.04 ms (about 50x faster, and over 100x on larger notes).
- Exporting to HTML, PDF and Word parses the document in a single pass, nearly doubling export event throughput.

## [0.25.1] - 2026-12-07

### Fixed

- Vim keys: the editor's thin Insert mode caret no longer shows through the corners of the Normal and Visual mode block caret.

## [0.25.0] - 2026-12-04

### Added

- Relative line numbers (Settings → Editor → Line numbers, or View → Toggle Relative Line Numbers for one window), following Zed: the caret's line keeps its own number and every other line shows how far away it is, so `5j` lands on the line marked 5. A wrapped paragraph or a folded section counts as one line, and in Visual mode the numbers count from the selection's moving end, where the caret is.
- Vim keys: Absolute line numbers in Insert mode (Settings → Editor → Vim keys) shows relative numbers in Normal and Visual mode and absolute ones while typing, as Zed's `toggle_relative_line_numbers`.

### Changed

- Vim keys: the Normal and Visual mode caret is a softer, rounded block tinted with the caret color, as tall as the Insert mode caret, with the character under it in the normal text color.

### Performance

- The preview reads a 12,000-line note in 2.7 ms instead of 3.0 ms after each edit, and the word count counts it in 0.18 ms instead of 0.26 ms.
- The preview frees the previous version of a long note in the background, after an edit, a theme change or switching notes; in a 12,000-line note this kept the UI thread busy for about 0.2 ms.
- Fix Lint Issues and fixing on save check that fixes keep a note's structure about 8% faster.

## [0.24.0] - 2026-12-03

### Added

- Vim keys in the editor (Settings → Editor → Vim keys), following Zed's vim mode. Normal mode moves with `h j k l`, `gj gk`, `w b e`, `0 ^ $`, `gg G` and counts such as `5j`; the `d`, `c` and `y` operators take a motion, as in `dw`, `c$` or `2dd`; and `x`, `X`, `D`, `C`, `s`, `S`, `Y`, `p`, `P`, `u` and `Ctrl-R` edit. `i`, `a`, `I`, `A`, `o` and `O` switch to Insert mode, with `o` on a list item starting the next item, and Esc switches back. The status bar and Zen show NORMAL or INSERT with the keys typed so far, and Normal mode draws a block caret.
- Vim keys: Visual (`v`) and Visual Line (`V`) modes, with `d`, `c`, `y`, `p`, `>`, `<`, `u`, `U`, `~`, `J`, `r`, `o`, `/` and `gv`; `v$` takes the line break, as in Vim, and dragging over text with the mouse also switches to Visual mode.
- Vim keys: text objects such as `iw`, `aw`, `is`, `ip`, `i"` and `a(`, plus `ih`/`ah` for a heading's section, `il`/`al` for a list item and `ic`/`ac` for a fenced code block, as in `dap` or `cih`.
- Vim keys: motions `f`, `t`, `F`, `T` with `;` and `,`, `%`, `{` `}`, `(` `)`, `]]` and `[[` between headings, `H` `M` `L`, `Ctrl-D` `Ctrl-U` `Ctrl-F` `Ctrl-B` and `zt` `zz` `zb`.
- Vim keys: `.` repeats the last change, and `3.` after an insert types it three times; `/`, `?`, `n`, `N`, `*` and `#` search; `r` (with Enter splitting the line), `J` (joining list items without their markers), `~`, `>>`, `<<`, `gu`, `gU` and `g~` edit; `Ctrl-W`, `Ctrl-U`, `Ctrl-T` and `Ctrl-D` work in Insert mode.
- View → Toggle Vim Mode (⌃⌘V) turns Vim keys on or off in every window.
- With Vim keys on, Normal mode switches macOS to an English keyboard so a Chinese, Japanese or Korean input method doesn't take its keys, and Insert mode switches back to your input method.

### Fixed

- Switch Folder's corners are cleanly rounded; square white corners no longer show past its border.

## [0.23.0] - 2026-12-02

### Added

- Paste an image into a note, such as a screenshot, and Neon saves it as `image-20261202-143015.png` in an `assets` folder beside the note and links it at the cursor. A TIFF or BMP is saved as PNG.
- Paste files copied in Finder, or drop them from Finder onto a note, to link them at the cursor. A file from outside the open folder is copied into `assets` first; one already in the folder is linked where it is.
- Settings → Editor → Attachments chooses whether pasted and dropped files go in `assets` or beside the note.
- Switch Folder (⇧⌘P, or click the folder's name at the top of the sidebar) lists the folders you've opened, each with where it is, to open one again without Finder. Return opens it in this window, ⌘Return in a new one; a folder already open in another window brings that window forward.
- Pin folders in Switch Folder (⌘P) to keep them at the top of the list; ⌘Delete removes a folder from the list and leaves it on disk. A folder that's gone is marked Not found.
- File → Open Recent lists the same folders, and the sidebar lists the most recent ones while no folder is open.

## [0.22.0] - 2026-12-02

### Added

- Open files follow changes other apps save to them, such as a sync, `git pull` or an agent editing the note. A tab without unsaved edits shows the new text at once, keeping its cursor and the line you are reading in place, and Undo brings back what it showed before; a tab with unsaved edits keeps them and says the file changed.
- When saving finds the file changed by another app, the dialog can also use the file’s version instead of yours; Undo brings your edits back.
- Settings → Editor shows which app Finder opens Markdown files in, with a Make Default button that asks macOS to use Neon (macOS 12 or later).

### Changed

- Neon now ranks itself a default editor for Markdown files instead of an alternate one, so Finder can pick it when you have not chosen an app.

### Removed

- Syntax colors for C, C++, CSS, Lua and Make code blocks; they show as plain text. Neon is about 4.4 MB smaller for each processor type (Apple Silicon, Intel).

### Fixed

- Saving no longer silently overwrites a file another app changed since Neon opened or saved it, such as a sync from another device or a `git pull`. With unsaved edits, Neon asks whether to replace the file; without, it shows the new version instead. A file rewritten with the same contents saves as usual.
- Guide lines under nested list items show in the editor; before, only a stray piece of them appeared in the status bar.

### Performance

- Memory taken to show a long code block or table in the preview is given back once it is no longer shown; before, up to 60 MB stayed until the window closed.
- The DMG download is about a third smaller.

## [0.21.0] - 2026-11-16

### Added

- Linting: rules for trailing spaces, blank lines, headings, list markers and numbering, emphasis, code fences, table alignment, ellipses and spacing between Chinese and English mark issues in the editor; Edit › Fix Lint Issues (⌥⇧F) fixes them in one undoable step.
- Saving can fix spacing issues (Settings › Editor › Linting, which also shows the ⌥⇧F shortcut and turns linting off everywhere). Fixes never touch code, math, HTML, Obsidian comments or link targets, and a fix that would change how the note reads is left out.
- A `.neonlint.toml` in a folder sets the lint rules for the notes in it and below, including file patterns to ignore, per-file overrides and custom find-and-replace patterns; `lint.toml` beside Neon's settings applies everywhere.

### Changed

- The sidebar slides open and closed instead of appearing at once; toggling it mid-way turns it around smoothly, and Reduce Motion keeps it instant.

## [0.20.0] - 2026-11-14

### Changed

- Full screen rounds the window's corners instead of filling the screen edge to edge.
- Outline drops its heading count and hangs each section's subheadings from a thin guide line; top-level headings read heavier and deeper ones quieter.

## [0.19.0] - 2026-11-14

### Added

- Outline in the sidebar (⌃⌘1, or View › Outline): the document's headings, indented by level. Click one to put the caret on it and bring it to the top; the row of the section you are writing or reading is lit as you go.
- Write `[TOC]` (or `[[_TOC_]]`) on a line of its own for a table of contents in the preview, in HTML, PDF and Word exports. Each entry goes to its heading and updates as headings change.
- Links to a heading work: `[Setup](#getting-started)` with GitHub's anchors, `[[#Heading]]`, and `[[Note#Heading]]` or `note.md#setup`, which open the note at that heading; a link to a heading that isn't there says so. Headings in exported HTML carry the same anchors, and Word exports link them too.

### Changed

- Sidebar: each row shows a folder or note icon, so notes read apart from folders at a glance.
- Sidebar: the selected row is a deeper gray than the row under the pointer, so the two no longer look the same.
- Sidebar: folders no longer show a file count beside their name; the folder's total stays in the sidebar header.
- Document header: the layout switch is a row of quiet icon buttons instead of a filled gray track; only the current layout is shaded, so the switch no longer outweighs the file name.
- Status bar: reading progress shows as a percentage only; the thin meter beside it is gone.

### Fixed

- The sidebar no longer gets narrower than its view switch and its hide button need, so they stay clear of the window controls and the document. A folder in a Git repository, with all five views, widens the sidebar a little.

## [0.18.0] - 2026-11-13

### Added

- Settings › Editor › Line length: turn on Readable line length to keep text in a centered column of about 80 characters in a wide window.

### Changed

- Text now fills the editor and the preview in a wide window, instead of a centered column. Turn on Readable line length in Settings for the column.
- In Split, the preview scrolls with the editor and keeps the text you see side by side, from the start of the note to its end. Scroll the preview yourself to read elsewhere; it follows again when the editor scrolls or the caret moves.
- Double-click a line in the editor in Split to bring the matching text in the preview level with it.
- Headings in the preview are smaller beside the body text, so a title no longer dwarfs the paragraph under it.

### Fixed

- Long lines in a preview code block scroll sideways with a trackpad swipe or Shift-scroll, instead of being cut off. Scrolling up and down over a code block moves the page, not the code.
- Wide tables in the preview scroll sideways instead of cutting off the columns past the edge.

## [0.17.0] - 2026-10-31

### Added

- Syntax colors for code blocks in the editor and the preview, in the theme's colors, for Bash, C, C++, CSS, Diff, Go, HTML, Java, JavaScript, JSON, Lua, Make, Python, Rust, SQL, TOML, TSX, TypeScript and YAML. Common short names and capitalized names work too, such as `py`, `sh`, `ts`, `Python` or `JSON`; other languages stay plain.
- The editor colors YAML or TOML front matter and HTML blocks by their syntax as well.

## [0.16.0] - 2026-10-31

### Changed

- Zen Mode now sits at the end of the Edit/Split/Preview switch, set apart by a thin line, so all the ways to view a note read as one control. Settings beside it is quieter.
- Zen Mode's button shows lines of text in a frame, in place of the camera-like viewfinder, so it reads as focusing on your writing.

## [0.15.0] - 2026-10-31

### Added

- The sidebar lists images, PDFs, audio, video and office documents beside your notes, with their extension shown, so a folder such as `assets` shows its files instead of “No Markdown files”. Code and other files stay hidden.
- Click an image in the sidebar, or select it and press Space, to view it. ← and → step through the other images in its folder, Insert Link (Return) adds it to the note at the cursor, and Open in Default App hands it to Preview or your chosen app. Other attachments open in their default app.
- Drag an attachment from the sidebar onto a note to insert a link to it at the cursor. An image gets a paragraph of its own, so the preview shows it.
- Copy Markdown Link in a file's right-click menu copies a link to it from the open note, such as `![photo](assets/photo.png)` or `[report.pdf](../assets/report.pdf)`.
- Neon updates itself: it checks for a new version once a day, after asking on the second launch, shows what changed and installs it when you agree. Neon › Check for Updates… checks right away. Updates are signed, and Neon refuses any that are not. Install this version by hand once; later versions arrive on their own.

## [0.14.1] - 2026-10-30

### Fixed

- The sidebar lists every folder, including ones with no Markdown files such as `assets`, which shows a "No Markdown files" row.

## [0.14.0] - 2026-10-30

### Added

- Search the open folder's Markdown files with ⌘⇧F or View › Search: matches show in the sidebar by file as you type, with Match Case, Match Whole Word and regular expressions. Return or ↓ opens the next match with it selected, ⇧Return or ↑ the previous one, and the arrows beside the count do the same. Open documents are searched with their unsaved edits, in English and Chinese; Whole Word finds a Chinese word inside a sentence, which has no spaces.
- Move a file or folder to the Trash from its right-click menu in the sidebar, or with ⌘⌫ while the sidebar has focus. Neon asks first, says when a folder holds files the sidebar doesn’t list or an open document has unsaved edits, and closes the tabs that showed what was moved. On a volume with no Trash, such as some network shares, it offers to delete the item immediately instead.

### Changed

- Find and Replace moves to ⌥⌘F, as in TextEdit and Pages, so ⌘⇧F can search the folder as it does in VS Code, Zed and Xcode.
- The sidebar's view switch shows for every folder, with Files and Search, and adds Changes and History for a folder in a Git repository.
- Settings writes shortcuts as ⌘1 and ⇧⌘L, as the menus and the Shortcuts section do, instead of Cmd+1 and Cmd+Shift+L.
- Find's Replace All button and the sidebar's tooltips use the same capitalization as the controls beside them.
- The Save button in the document header and the Edit button over a change are as tall as the controls beside them.
- Secondary text and the colors for Git status letters, line counts, callouts and messages are a shade deeper in the light theme, and red is lighter in the dark theme, so small text in them meets the WCAG AA contrast of 4.5:1 on the sidebar.

### Fixed

- The sidebar shows the Files, Changes and History switch as soon as Neon finds the folder is a Git repository, and ⌃⇧G or View › Changes and History switch the sidebar at once instead of leaving it on the file list.
- Front matter properties in a narrow preview, such as beside another document, keep short values on one line instead of wrapping them word by word.
- An empty document's placeholder reads "Start writing…" and fits a narrow pane instead of being cut off mid-sentence.
- A diff in Changes or History meets the sheet's header and footer with one hairline instead of a doubled one.
- A folder with no Markdown files offers one New File… button that fits the sidebar, instead of two buttons running to its edges; New Folder stays in the sidebar's header.

## [0.13.1] - 2026-10-29

### Fixed

- Slash command templates treat their filler words as placeholders: clicking or moving the cursor into `text` or `url` in `/link`, `alt text` or `path` in `/image`, or a `/table` column name selects it, so typing replaces it instead of having to delete it first.
- ⌘P and other shortcuts work right after committing every change, instead of doing nothing until you click in the window.

## [0.13.0] - 2026-10-28

### Added

- Settings › Editor has a Default view: pick Editor, Split or Preview from miniatures of each layout, and new windows open in it. Split stays the default.
- Rename a file or folder from its right-click menu in the sidebar, or with Return while the sidebar has focus: the name turns into a field, Return or a click elsewhere renames it and Escape keeps the old name. A file's `.md` stays unless you type another, a taken name is never overwritten, and open tabs follow the file to its new name with their unsaved edits.

### Fixed

- ⌘P pushes on the first press, including right after a commit in Neon or in Terminal, instead of doing nothing until the window catches up; when there is nothing to push it says so.
- ⌘B and ⌘I work like a word processor and agree with the preview: they remove bold or italic from text that has it, including part of a bold phrase, style partly styled text as a whole, style the word at the cursor instead of typing an empty `****`, style each list item, heading or paragraph of a selection separately, trim spaces at the selection ends, and leave code, HTML, front matter, callout kinds, link targets and reference labels alone.
- The slash command menu follows the editor's font size instead of staying at a small fixed size, fits its descriptions and previews, and no longer shows a clipped "markdown" label in the preview.

### Performance

- Return in a list and the slash command menu check for code fences about ten times faster in long documents.

## [0.12.0] - 2026-10-25

### Added

- Split tabs show two documents side by side in one tab: ⌘D opens an empty pane to the right of the document and ⌘⇧D to its left, and the next file opened fills it. Dragging a file from the sidebar onto the left or right half of the document opens it there, beside the document or in place of the pane it is dropped on. The tab names both documents with the focused one in front; ⌥⌘← and ⌥⌘→ move between the panes, ⌘W closes the focused one and the tab's close button closes both. Each pane follows the Editor, Split or Preview layout.
- Settings has a Shortcuts section that lists the keyboard shortcuts by menu and by the area they work in, with a field to search them by name.
- ⌘P pushes the current branch, as the Push button in the Changes view does.

### Changed

- A file in the sidebar opens when the click ends rather than when it starts, so it can be dragged to a pane instead.
- ⌘D splits the tab even while the sidebar has focus, so it no longer duplicates the selected file there; Duplicate stays in the file's right-click menu.

- Diffs tint each changed line, so a reworked paragraph reads as one block with its changed words darker inside, instead of scattered marks with white gaps. In History, a commit that changed one file no longer repeats its counts in the title.

## [0.11.0] - 2026-10-25

### Added

- A folder in a Git repository gets a Changes view in the sidebar (⌃⇧G; ⌘⇧E returns to Files): changed files grouped by folder with Git's status letters, a ring at each row's end to stage a file or a whole folder, a message, Commit (⌘↩) and Push. Picking a file shows what changed since the last commit in the sheet, with + and − beside each line and changed words marked inside it; Escape or Edit goes back to writing.
- History in the sidebar draws the commits of every branch as a graph, each branch in its own colored lane with its merges and forks, with branch names in their lane's color, tags, authors and times; picking a commit shows what it changed.
- Right-click a file or folder in the sidebar to Copy, Paste, Duplicate, Copy Path or Reveal in Finder; with the sidebar focused, ⌘C, ⌘V, ⌘D, ⌥⌘C and ⌥⌘R do the same, and the folder's ⋯ menu can paste too. A copy never overwrites: a taken name becomes "name copy", "name copy 2" and so on, a folder copy brings its images and other files along, and a folder cannot be pasted into itself.
- The word count in the status bar shows the selection's words beside the total while text is selected, as in "250/500 words".

## [0.10.0] - 2026-10-23

### Added

- Zoom In (⌘=), Zoom Out (⌘-) and Actual Size (⌘0) in the View menu make the editor and preview text bigger or smaller together, saved like the size chosen in Settings.
- The preview shows Obsidian and GitHub callouts (`> [!tip] Title`) as tinted panels with an icon, in the color of their kind.
- `==Highlighted==` text shows with a soft accent wash in the preview; an escaped `\==` stays as typed, as in Obsidian.
- Inline `code` and highlights in the preview sit on rounded chips a little shorter than the line, instead of square blocks the full line height.
- `[[Wikilinks]]` and links to other Markdown files open the note in Neon: a note already open comes forward, and a tab with unsaved edits is kept by opening the note in a new tab. A note that is not beside the document is found by name anywhere in the open folder, as in Obsidian.
- Front matter shows as quiet properties above the document, keys beside values, instead of a YAML code block; lists join with commas and `|` and `>` blocks keep or fold their lines.

### Changed

- The preview reads in Charter at size 17 with more open leading and lighter, semibold headings; choose System default in Settings for SF Pro.
- The Editor layout centers the text in a column about 80 characters wide, and the margins beside it scroll the text; the column widens for line numbers, so the text keeps its width with them on.
- Markdown symbols in the editor (`#`, `>`, `1.`, `---`) are a quiet gray instead of the accent color, so the words lead.
- Line numbers are off by default for new settings; Cmd+Shift+L or Settings turns them on.
- Inline code in the preview is set in PT Mono when its letters stand closer to the height of the text's than the theme's monospace font, so code no longer looks larger than the Charter around it.
- The sidebar lists notes by name alone, without file icons or the `.md` extension, and the selected row is a neutral gray instead of an orange tint.
- A nested list sits as close to its parent item as the items sit to each other.
- An image that cannot load shows which path it looked for.
- Nested list items in the editor hang from one continuous line under their parent's marker, running past wrapped lines, instead of short ticks beside each line; the line around the item you are editing is a little darker.
- HTML, PDF and Word exports show callouts as tinted panels with their title, highlights on the same wash, `[[wikilinks]]` as links to the note and front matter as a table of properties, as the preview does, instead of plain text and a YAML block.

### Fixed

- Links and images with escaped characters, such as `My%20Note.md`, open the file they name.
- The editor stays on the line you were reading when the text size or font changes, instead of jumping hundreds of lines in a long document.
- Code and highlight chips in centered and right-aligned table cells sit behind their text instead of at the cell's left, and end before the space a line wraps at.

## [0.9.1] - 2026-10-22

### Changed

- Zen Mode's footer shows Editor · Preview and Exit Zen Mode as plain muted words instead of a boxed switch, with the current view in full ink and no background on hover.
- Zen Mode always opens on the source, ready to type in, even from the Preview layout; Cmd+3 still shows the preview.
- In Zen Mode, the line you type on reaches the middle of the screen from the first line of the document, not only once the text is long enough to scroll.
- Zen Mode's footer fades away once you start typing and comes back when you move the pointer, and the paragraphs away from the caret fade further back.
- The header's top right is quieter: the Editor, Split and Preview switch shows icons only, with each name and shortcut in its tooltip, and sits beside the Zen button, with Settings at the far edge.
- Save always appears at the start of the header's right-hand controls when there are edits to save, instead of moving between the title and the view controls as tabs open and close.

### Fixed

- The sidebar keeps its width when you hide and show it, instead of coming back wider.
- The split between editor and preview keeps its position when you switch layouts or hide the sidebar.

## [0.9.0] - 2026-10-21

### Added

- Zen Mode (Control-Cmd-Z, the Zen button in the header, or View > Toggle Zen Mode) shows the document alone, full screen, in a centered column: the paragraph you are writing stays at full strength while the rest fades back, and the line you type on or click glides to the middle of the screen. A switch under the column, or Cmd+1 and Cmd+3, moves between the source and the preview; Esc, the same shortcut or Exit Zen Mode returns to the layout you left.

### Changed

- Find (Cmd+F) and Find and Replace (Cmd+Shift+F) open a compact bar at the editor's top right instead of a strip across the whole editor; it shows the match count as "3 of 12" and Enter reveals the first match before moving on, and Esc closes it from the bar or the editor.
- Focused fields and controls show a thin accent border instead of a soft orange glow around it.
- The status bar shows how far you have read as a percentage with a small meter at its right edge, without the "Editor" or "Preview" prefix, and its numbers keep their place as they change.

## [0.8.0] - 2026-10-20

### Added

- Open several files in one window as tabs: Cmd+T opens a new tab, and a file picked in the sidebar opens in the tab you are on. Each tab keeps its own edits, undo history and scroll position.
- Switch tabs by clicking them, with Control-Tab and Control-Shift-Tab, or with Cmd+} and Cmd+{.
- Close a tab with Cmd+W, its close button or a middle click; a tab with unsaved edits asks first.

### Changed

- Cmd+W closes the current tab, and the window once its last tab closes; Close Window moves to Cmd+Shift+W.
- Opening a file that a tab already shows, from the sidebar, Open File or Finder, switches to that tab instead of opening it again.
- Closing a window or quitting asks before discarding unsaved edits in any of its tabs, not only the one shown.
- Open File and New File ask about unsaved edits after you choose the file instead of before, so choosing a file another tab shows just switches to it.

### Fixed

- Show the preview in the font and size saved in Settings as soon as a window opens; they used to apply only after being changed again.

## [0.7.0] - 2026-10-20

### Added

- Reopen the folder and file you last worked on when Neon starts, or when you click the Dock icon with no windows open. A file opened from Finder or the command line takes their place, and a folder or file that no longer exists is skipped.

### Changed

- Break the line in the preview and in exports wherever the source has a single newline, instead of joining the two lines into one paragraph line.
- Polish the title bar: a chevron separates the folder from the file, the file's extension is dimmed so its name stands out, and the settings button sits further from the layout switcher.
- Show an icon beside each mode in the Editor, Split and Preview switcher, with smaller labels that fit the control.

### Fixed

- Show the full focus ring around the name field in the New Folder dialog; its top edge was cut off.

## [0.6.1] - 2026-10-20

### Performance

- Keep preview images no wider than the preview can show: a 4,000 × 3,000 photo now takes 12.6 MB of memory instead of 48 MB, and the same reduction applies to its GPU copy.
- Shrink the app from 30.1 to 16.2 MB on Apple Silicon by building with full link-time optimization and without debug symbols.
- Bold and Italic shortcuts read only the selected lines instead of copying the whole document on each press.

## [0.6.0] - 2026-10-19

### Added

- New Folder creates a folder in the sidebar, inside the selected folder or beside the selected file. Use the folder button in the sidebar header, File > New Folder…, or Cmd+Shift+N. A name that is already taken is flagged in the dialog before anything is created.
- Line numbers beside the editor can be hidden: Cmd+Shift+L toggles them in the current window, and Settings > Editor sets whether they show by default.

### Changed

- The sidebar shows empty folders, with an "Empty" row inside that selects the folder when clicked. Folders that hold only non-Markdown files stay hidden.
- The sidebar tree draws indent guides, shows how many Markdown files a collapsed folder holds, and dims file extensions.
- Clicking empty space in the sidebar clears the selection, so New File and New Folder go to the top of the open folder.

## [0.5.2] - 2026-10-19

### Fixed

- The word count counts each Chinese and Japanese character as one word, instead of counting a whole unspaced sentence as one. Markdown markers such as `#` and `-` no longer count as words.

## [0.5.1] - 2026-10-19

### Added

- Each release lists SHA-256 checksums and a build provenance attestation, so a download can be checked against the source it was built from.

### Changed

- Neon is signed with an Apple Developer ID and notarized by Apple, so macOS opens it without asking for approval first.

## [0.5.0] - 2026-10-19

### Added

- Enter on a list item starts the next one: `- ` bullets keep their marker and indent, numbered items count up, and tasks continue unchecked. Enter on an empty item ends the list; Shift+Enter inserts a plain newline.
- Tab on a list item indents the whole item one level, making it a child of the item above. Shift+Tab moves it back out.
- Settings are remembered: the appearance and each pane's font and size are saved and restored the next time Neon opens.
- Cmd+B and Cmd+I make the selection bold or italic, and pressing them again removes the markers. With no selection they insert an empty pair with the cursor inside.

### Changed

- Toggle Sidebar moves to Cmd+Shift+B, freeing Cmd+B for bold.

### Fixed

- Saving with Cmd+S no longer reopens a hidden sidebar. Cmd+Shift+B still toggles it.
- The input method's candidate window stays at the caret when typing fast, instead of lagging a few characters behind and jumping forward.

## [0.4.0] - 2026-10-17

### Added

- Install instructions for allowing the first launch with one Terminal command instead of System Settings.
- Tab in the slash command menu completes the highlighted command, such as `/table `, so you can add an argument before inserting it.
- Export to HTML, PDF or Word from File > Export, set in the preview's font and size, with code in the monospace font. Local images are embedded, Word documents use Word's heading and list styles, and a failed export never leaves a partial file or damages an existing one.

### Changed

- Lighten the dark theme to match Zed's One Dark: blue-gray surfaces instead of near-black, with comments and link addresses brightened to stay readable.

## [0.3.0] - 2026-10-17

### Added

- Neon light and dark themes: graphite surfaces with the icon's orange reserved for the caret, selection, unsaved state and checked tasks.
- Markdown syntax colors in the editor that match the theme, with heading and list markers in the accent color.
- Guidance when the sidebar has no folder or no Markdown files, and when the preview has nothing to show.
- Settings page, opened with Cmd+, or Neon > Settings…, with Appearance and Typography sections. Escape or Done returns to the document.
- Choose System, Light or Dark appearance in Settings. System follows the macOS setting as it changes.
- List each font in the font picker in its own typeface, and reset the editor or preview typography to its defaults.
- Add a reproducible macOS memory benchmark covering startup, editing, images, large blocks, folders and document release.
- Slash commands: type `/` on an empty line to insert a bulleted, numbered or task list, a code block, a link, an image or a table, with a preview of the Markdown in the menu. Add a size after the command, such as `/bullet 5` or `/table 4x5` (columns x rows), or a language, such as `/code rust`. Escape closes the menu until you type `/` again.

### Changed

- Show the editor and preview on one rounded sheet inside a single window frame, with one divider in Split instead of two bordered panels and their labels.
- Mark unsaved changes next to the file name with a dot and "Edited", followed by a Save button that shows only while there is something to save.
- Show the folder name in the title bar only while the sidebar is hidden.
- Give sidebar rows rounded selection, disclosure chevrons and aligned icons, and highlight the open file.
- Tighten preview typography: a 40 rem reading column, headings spaced closer to the text they introduce, no heading underlines, framed code blocks and tables, accent-underlined links, and dimmed completed tasks.
- Run the sidebar the full height of the window, with the window controls and the sidebar button in its top row.
- Give the document sheet its own header and footer: the file name and view controls above the text, the cursor position, reading progress and word count below it.
- Move Open Folder and Refresh Folder into a folder menu in the sidebar header, which shows a spinner while the folder is read.
- Name the sidebar button by what it does: Hide sidebar or Show sidebar.
- Replace the Typography dialog and its View menu item with the Settings page, opened from the gear button in the document header; font samples render on the document surface.
- Show the FPS counter only in builds with the `diagnostics` feature.

### Performance

- Release hidden previews and their images in Editor mode and Settings, rebuilding from the latest text when shown again.
- Keep preview images in a document-owned cache with a 64 MiB retention target, releasing them when switching documents; visible images may exceed the target.
- Render long lists in visible chunks instead of laying out every item at once.
- Create font pickers only while Typography settings are open, sharing installed font names across windows.
- Remove profiler allocations from ordinary builds and stop retaining intermediate text snapshots during background syntax highlighting.

## [0.2.0] - 2026-10-17

### Added

- Open folders and navigate nested Markdown files in a resizable sidebar, with folder refresh and keyboard navigation.
- Create Markdown files in the selected folder and save from the workspace toolbar.
- Choose installed fonts and text sizes independently for the editor and preview through Typography settings.
- Show the percentage of the file viewed in the current panel and window FPS in the status bar.

### Changed

- Simplify the workspace with a compact title bar, sidebar file actions, denser navigation, and labeled document panes.
- Refine Typography settings with paired font and size controls and live samples.
- Give the editor and preview panels matching rounded corners and inset borders in every layout.
- Remove the title bar divider above the rounded panels.
- Show the split divider only while hovering or resizing the panels.
- Update the preview at most every 200 ms while typing; a single edit still shows at once.

### Performance

- Show typed characters a full display refresh sooner by presenting the frame right after each keystroke instead of waiting for the next refresh.
- Keep syntax highlighting off the keystroke path: long documents reparse in the background while typing stays under 2 ms per key.
- Redraw only the editor while typing; the preview, its scrollbar and the sidebar reuse their last frame.

## [0.1.0] - 2026-10-16

First release.

### Added

- Markdown editor with syntax highlighting, built on GPUI; handles files of tens of thousands of lines.
- Live preview: headings, emphasis, links, task lists, nested and numbered lists, block quotes, code blocks, tables with column alignment, images, footnotes and YAML front matter.
- Editor, Split and Preview layouts, switched with ⌘1, ⌘2 and ⌘3; in Split, the preview follows the editor's cursor.
- Open (⌘O), Save (⌘S) and Save As (⌘⇧S), with a confirmation before discarding unsaved changes.
- Open Markdown files from Finder; a file that is already open comes to the front instead of opening twice.
- Light and dark appearance that follows the system, with a manual toggle in the View menu.
- Status bar with the cursor position and word count.

### Performance

- The preview parses on a background thread and re-lays out only the blocks an edit changed, so typing stays responsive in large documents.
