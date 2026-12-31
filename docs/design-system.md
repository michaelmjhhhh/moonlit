# Moonlit Design System

This document is the normative reference for Moonlit's visual language, design tokens, surfaces, typography, and chrome geometry. If a value here disagrees with the implementation, the code is the source of truth and this document should be updated to match.

## Sources of Truth

| Area | Location |
|---|---|
| Semantic color tokens, base radii, syntax highlight | `crates/workspace/themes/moonlit.json`, `crates/workspace/src/theme.rs` |
| Chrome sizing, shadows, sidebar surface, icon controls | `crates/workspace/src/chrome.rs` |
| Window chrome, layout constants, sidebar motion | `crates/workspace/src/lib.rs`, `crates/workspace/src/workspace.rs`, `crates/workspace/src/workspace/tabs.rs` |
| Editor and preview default fonts and zoom scale | `crates/workspace/src/typography.rs` |
| Markdown preview typography, block rhythm, derived palette | `crates/markdown_preview/src/blocks.rs`, `crates/markdown_preview/src/mermaid.rs` |
| Settings responsive column layout | `crates/workspace/src/settings.rs` |
| Home folder card palette and spring motion | `crates/workspace/src/workspace/home.rs` |
| Git history graph lanes and diff headers | `crates/workspace/src/workspace/history.rs`, `crates/workspace/src/workspace/changes.rs` |
| File tree SVG icon set | `crates/workspace/src/file_icons.rs`, `crates/workspace/assets/file_icons/` |
| Base desktop component & UX guidelines | `gpui-kit` (`.agents/skills/gpui-kit-design-guides/references/design-guides.md`) |

## 1. Visual Principles

1. **Neutral surfaces, purple accent.** Both light and dark themes use low-saturation neutral grays for chrome and canvas. Moonlit purple (`#7638a4` light / `#ce9bf8` dark) is reserved for primary actions, caret, links, selection tints, task checkboxes, drag/drop feedback, and unsaved tab indicators.
2. **Sunken translucent sidebar beside a full-bleed plane.** On macOS, windows enable `WindowBackgroundAppearance::Blurred` at creation (`lib.rs`); outside full screen, `chrome::sunken_sidebar_bg` paints `sidebar` at `0.78` (light) / `0.80` (dark) opacity and falls back to opaque `sidebar` in full screen. The main canvas (document, Home, or Settings) is an opaque `background` surface flush with the top, right, and bottom window edges — no outer gutter, border, or inset card — separated from the sidebar only by `chrome::plane_shadow`.
3. **Hairline ring shadows instead of double borders.** Floating panels and resting cards use a crisp `0.5px` ring shadow layered over a soft drop shadow (`chrome::floating_surface_shadow`, `chrome::card_edge_shadow`) rather than combining a `1px` border with a blur shadow.
4. **Quiet chrome until needed.** A single document tab stays transparent until hovered. With multiple tabs, the active tab joins the document surface and covers the title bar’s bottom rule. The document workspace status bar is transparent with no top divider and hides scroll percentage when the note fits without scrolling. The Diff footer only appears when the selected file has unsaved edits (Commit footers keep `StatusBar`'s `1px` `border` top rule). Global focus rings are disabled (`theme.focus_ring = false`); interactive controls rely on explicit hover, active, selected, and keyboard-focus treatments.

## 2. Color Tokens

All semantic color tokens live in `crates/workspace/themes/moonlit.json` under `Moonlit Light` and `Moonlit Dark` and are read at runtime through `cx.theme()`. The tables below cover the primary tokens used across Moonlit; `moonlit.json` is the exhaustive registry (including `table.*`, `skeleton.background`, `accordion.background`, and all `highlight.syntax.*` scopes).

### Surfaces and Text

| Token (`moonlit.json`) | Light | Dark | Usage |
|---|---|---|---|
| `background` | `#ffffff` | `#1c1c1e` | Document, Home, and Settings canvas |
| `foreground` | `#161618` | `#ededef` | Primary text and active icons |
| `muted.background` | `#00000007` | `#ffffff0a` | Subtle neutral fills |
| `muted.foreground` | `#6e6f75` | `#a0a0a6` | Secondary text, inactive icons, metadata, placeholders |
| `accent.background` | `#00000011` | `#ffffff15` | Emphasized hover/selected fills, active dark segment |
| `accent.foreground` | `#161618` | `#ededef` | Text on accent fills |
| `popover.background` | `#ffffff` | `#252528` | Menus, Find bar, Slash menu, drag chips |
| `popover.foreground` | `#161618` | `#ededef` | Text inside floating surfaces |
| `group_box.background` | `#f8f8f9` | `#242427` | Grouped setting cards and recessed containers |
| `overlay` | `#1616182b` | `#00000073` | Modal dialog backdrop scrim |

### Borders, Focus, and Selection

| Token | Light | Dark | Usage |
|---|---|---|---|
| `border` | `#0000000f` | `#ffffff12` | Hairline separators, code/table/rule outlines |
| `input.border` | `#d8d8dc` | `#ffffff22` | Text inputs, selects, keyboard keycaps |
| `window.border` | `#d8d8dc` | `#2c2c30` | Outer window frame |
| `ring` | `#7638a4` | `#ce9bf8` | Focus highlights |
| `caret` | `#7638a4` | `#ce9bf8` | Editor text cursor |
| `selection.background` | `#7638a426` | `#ce9bf838` | Text selection highlight |
| `drag_border` | `#7638a4` | `#ce9bf8` | Active drag insertion indicator |
| `drop_target.background` | `#7638a41a` | `#ce9bf81a` | Drag-over tint for drop zones |

### Brand, Controls, and Links

| Token | Light | Dark | Usage |
|---|---|---|---|
| `primary.background` | `#7638a4` | `#ce9bf8` | Primary buttons, checked task boxes, dirty tab dot, preview link underlines |
| `primary.hover.background` | `#65298f` | `#debbff` | Primary button hover |
| `primary.active.background` | `#522076` | `#b67ce8` | Primary button pressed |
| `primary.foreground` | `#ffffff` | `#23132f` | Text/icons on primary fill |
| `secondary.background` | `#efefee` | `#28282b` | Secondary buttons, dark paper sheet fill, Mermaid surfaces |
| `secondary.hover.background` | `#e6e6e5` | `#303034` | Secondary button hover |
| `secondary.active.background` | `#dcdcdb` | `#3a3a3f` | Secondary button pressed |
| `secondary.foreground` | `#161618` | `#ededef` | Text on secondary fill |
| `link.foreground` | `#7638a4` | `#ce9bf8` | Settings `Link` controls, preview TOC hover (preview inline links underline with `primary`) |
| `link.hover.foreground` | `#65298f` | `#e5c9ff` | Link hover |
| `link.active.foreground` | `#522076` | `#b67ce8` | Link pressed |
| `switch.background` | `#d6d8de` | `#3e3e44` | Unchecked switch track |
| `slider.bar.background` / `slider.thumb.background` | `#7638a4` / `#ffffff` | `#ce9bf8` / `#ededef` | Slider fill and thumb |
| `progress_bar.background` | `#7638a4` | `#ce9bf8` | Progress bar fill |
| `scrollbar.thumb.background` | `#1a1b2033` | `#ffffff2e` | Resting scrollbar thumb |
| `scrollbar.thumb.hover.background` | `#1a1b2059` | `#ffffff4d` | Hovered scrollbar thumb |

### Semantic Status and Series

| Token | Light (`bg` / `fg`) | Dark (`bg` / `fg`) | Usage |
|---|---|---|---|
| `danger` | `#c4242a` / `#ffffff` | `#f68488` / `#2a1012` | Destructive actions, Danger callouts, errors, diff deletions |
| `warning` | `#8a5d00` / `#ffffff` | `#f0b429` / `#1a1b20` | Warning/Question callouts, Vim Visual badge |
| `success` | `#1a734c` / `#ffffff` | `#3fb37f` / `#0f1a14` | Tip/Success callouts, Vim Insert badge, diff additions |
| `info` | `#1c64bd` / `#ffffff` | `#4fa3f7` / `#0e1724` | Note callouts, informational states |
| `chart.1`–`chart.5` | `#7638a4`, `#3a6fd8`, `#178a85`, `#8452d1`, `#a87717` | `#ce9bf8`, `#5b8ff0`, `#33b3ad`, `#a77cf0`, `#e0a93a` | Mermaid diagram accents, Git History commit graph lanes and ref pills |

Quote callouts (`CalloutTone::Quote`) use `muted_foreground`. Vim status badges (`crates/workspace/src/vim/mod.rs`) map `Normal` → `primary`, `Insert` → `success`, `Visual` / `VisualLine` → `warning`.

### Shell, Sidebar, Tabs, and Lists

| Token | Light | Dark | Usage |
|---|---|---|---|
| `title_bar.background` / `.border` | `#f3f3f4` / `#0000000e` | `#18181a` / `#ffffff10` | Window title bar (painted transparent over shell) |
| `sidebar.background` / `.border` | `#f3f3f4` / `#0000000e` | `#18181a` / `#ffffff10` | Sunken sidebar base color |
| `sidebar.accent.background` | `#0000000a` | `#ffffff0b` | Sidebar hover/active accent |
| `list.hover.background` | `#0000000a` | `#ffffff0b` | Hovered list, tree, and tab rows |
| `list.active.background` | `#00000012` | `#ffffff14` | Selected list, tree, and Slash menu rows |
| `tab.foreground` / `tab.active.foreground` | `#6e6f75` / `#161618` | `#a0a0a6` / `#ededef` | Inactive and active tab labels |
| `tab_bar.background` | `#ffffff` | `#1c1c1e` | Multi-tab strip matches the document surface. The 1px bottom rule uses `chrome::tab_outline` (`input.border` at 65% opacity). |
| `tab.active.background` | `#ffffff` | `#1c1c1e` | Masks the bottom rule under the active tab. A continuous 1px stroke in `chrome::tab_outline` joins the rule with 6px outward curves and 10px upper corners at the default scale. |
| `tab_bar.segmented.background` | `#f2f2f3` | `#252528` | Drawing style palette segmented tracks |
| `status_bar.background` / `.border` | `#ffffff` / `#0000000c` | `#1c1c1e` / `#ffffff10` | Footer defaults (workspace sheet uses transparent + borderless) |

### Editor and Markdown Syntax Highlight

| Token (`highlight`) | Light | Dark |
|---|---|---|
| `editor.background` / `editor.gutter.background` | `#ffffff` | `#1c1c1e` |
| `editor.foreground` | `#2a2b31` | `#e8e8ea` |
| `editor.active_line.background` | `#f6f6f8` | `#ffffff07` |
| `editor.line_number` / `editor.active_line_number` | `#b6b8c0` / `#5f626c` | `#ffffff38` / `#ffffffa0` |
| `syntax.title` / `syntax.emphasis.strong` | `#111216` (700) | `#f6f3ef` (700) |
| `syntax.link_text` | `#7638a4` | `#ce9bf8` |
| `syntax.text.code.span` / `syntax.string` | `#19764f` | `#9fd4b5` |
| `syntax.keyword` / `syntax.label` | `#7a3fd1` | `#c7a3ff` |
| `syntax.function` / `syntax.tag` / `syntax.attribute` | `#2f62b8` | `#8fb8f0` |
| `syntax.type` / `syntax.constructor` | `#9a6400` | `#e9c46a` |
| `syntax.number` / `syntax.boolean` / `syntax.constant` | `#b5520f` | `#f2a65a` |
| `syntax.comment` / `syntax.link_uri` | `#8a8d97` (italic) | `#878a98` (italic) |

### Derived Theme Colors in Code

Keep derived surfaces computed from `cx.theme()` instead of hardcoding new hex values:

- `chrome::divider_color`: `muted_foreground` at `0.22` opacity for sidebar switch dividers. Adjacent inactive tabs use a short vertical `input.border` separator.
- `chrome::sidebar_icon_color`: `foreground` when selected, `sidebar_foreground` at `0.68` opacity otherwise.
- On translucent sidebars, folder search and the Git commit box use `sidebar_accent` with a transparent resting border and a `ring` focus border. Inline rename keeps its input surface and adds a focused `ring` shadow at 16% opacity with 3px blur and 2px spread.
- Home renders full-bleed without duplicating the sidebar folder list. When populated, Home places New Drawing next to New Note in its header; when empty, the header hides so the centered empty state owns the actions. Folder headers use the Shapes icon between New File and New Folder when populated, and hide those creation icons when empty so the empty state's text-labeled actions stay unduplicated.
- New File, New Drawing, Open Folder, Push and disabled Commit use ghost buttons on translucent sidebars. Enabled Commit stays primary. Sidebar tools use `list_hover` on hover and `list_active` when pressed or selected. Opaque sidebars keep the standard control styles.
- `chrome::sunken_sidebar_bg`: `sidebar` at `0.78` (light) / `0.80` (dark) opacity on non-fullscreen macOS; opaque `sidebar` elsewhere.
- Markdown preview (`blocks.rs`, `Palette::from_theme`):
  - `code_chip`: `foreground` at `4.5%` (light) / `7.5%` (dark); `code_chip_border`: `foreground` at `7.5%` (light) / `10%` (dark). Inline code inherits the surrounding text color.
  - `code_background`: `foreground` at `3%` / `5.5%`.
  - `table_head`: `foreground` at `3.5%` / `5%`.
  - `quote_border`: `foreground` at `22%` / `30%`; `quote_text`: `foreground` at `74%` / `78%`.
  - `highlight`: `primary` at `18%` / `30%` (inside callouts, callout tone color at `highlight_opacity + 0.1`).
  - Callout cards: tone color at `7.5%` fill and `18%` border.
- Mermaid diagrams use `build_mermaid_theme` in `crates/markdown_preview/src/mermaid.rs` to map `background`, `secondary` (surface), `muted` (container), `border`, `foreground` (text), `warning`, `danger` (error), and 8 accents `[chart_1..chart_5, info, success, warning]`. HTML, PDF and Word exports use this mapping with Moonlit Light and the preview font, including when the app uses Moonlit Dark.
- Git History (`crates/workspace/src/workspace/history.rs`): lane palette `[chart_1..chart_5]`; lane ref pills use `lane_color` at `14%` fill with `lane_color` text; neutral ref pills use `muted` fill with `muted_foreground` text.
- Editor list indent guides (`crates/workspace/src/list_guides.rs`): active guide uses `muted_foreground` at `0.45` opacity; inactive guide uses `border`.

## 3. Radius Scale

Base radii are set in `moonlit.json` and exposed as `theme.radius` and `theme.radius_lg`.

| Token / Value | Size | Usage |
|---|---|---|
| `px(4.)` | `4px` | Vim mode badge |
| `px(5.)` | `5px` | Preview task checkboxes |
| `theme.radius - 0.125rem` | `5px` (at 16px rem) | Buttons inside Drawing style segmented controls |
| `theme.radius` | `7px` | Buttons, inputs, tab hover fills, Slash menu rows, drag/drop chips, Mermaid hover pills |
| `chrome::SIDEBAR_ROW_RADIUS_REMS` | `0.5rem` (`8px`) | Sidebar navigation and Home/Settings sidebar rows |
| `theme.radius_lg` | `12px` | Floating panels (Find bar, Slash menu), Settings cards, code blocks, callouts, tables, Mermaid cards |
| `rounded_full()` | Pill | Unsaved dirty dot, blockquote vertical bar, Git ref pills |
| `FULLSCREEN_CORNER_RADIUS` | `20px` (fixed `px`, not rem-scaled) | macOS fullscreen display corner geometry |

## 4. Shadow Ladder

All chrome shadows live in `crates/workspace/src/chrome.rs`. Elevated cards and floating surfaces pair a crisp `0.5px` ring (hairline) with a tuned drop shadow; the canvas plane casts a crisp leftward `-0.5px` hairline edge (plus a dynamic shade while sliding) over the sunken sidebar.

| Level | Helper | Light | Dark | Usage |
|---|---|---|---|---|
| 0 — Plane | `chrome::plane_shadow(sliding_peak, cx)` | `-0.5px 0 0` black 8% (no resting blur; while sliding, `-3p px 0 8p px -1px` black `8p%`) | `-0.5px 0 0` black 60% (no resting blur; while sliding, `-3p px 0 8p px -1px` black `24p%`) | Left edge of the full-bleed document, Home, and Settings canvas over the sunken sidebar |
| 1 — Segment | `chrome::segment_shadow(cx)` | `0 0 0 0.5px` black 6% + `0 1px 2px` black 6% | None | Active button inside Drawing style segmented controls |
| 1 — Card | `chrome::card_edge_shadow(cx)` | `0 0 0 0.5px` black 8% + `0 1px 2px` black 4% | `0 0 0 0.5px` white 11% + `0 1px 2px` black 30% | Resting elevated cards in Settings |
| 2 — Floating | `chrome::floating_surface_shadow(cx)` | `0 0 0 0.5px` black 8% + `0 2px 4px -1px` black 5% + `0 6px 14px -4px` black 9% | `0 0 0 0.5px` white 14% + `0 6px 16px -4px` black 36% | Find bar, Slash menu & preview, drawing controls, drag chips, drop-zone hint pills |
| Special — Illustration | `home.rs` (`paint_drop_shadows`) | Paper `0 3px 10px` black 7%; glass front `0 (8+6l)px (20+10l)px -2px` black `(6+4l)%` | Paper black 32%; glass front black `(34+10l)%` | Home glass folder cards (canvas-painted artwork, not general UI chrome) |

**GPUI constraint:** GPUI paints `BoxShadow` underneath the element box. Any element carrying `plane_shadow`, `card_edge_shadow`, or `floating_surface_shadow` must paint an opaque fill (`theme.background`, `theme.group_box`, or `theme.popover`) so the shadow does not bleed through the surface.

## 5. Layout, Chrome Geometry, and Motion

### Window and Chrome Constants

| Constant | Value | File | Purpose |
|---|---|---|---|
| `TRAFFIC_LIGHT_OFFSET_X/Y_PX` | `12px`, `13px` | `lib.rs` | macOS traffic light origin |
| `WINDOW_CONTROLS_END` | `78px` (fixed `px`, not rem-scaled) | `workspace.rs` | Title-bar leading clearance on non-fullscreen macOS |
| `TITLE_BAR_REMS` | `2.5rem` (`40px`) | `workspace.rs` | Title bar height, top inset for the full-bleed canvas, and `0.5rem` trailing inset (aligning the `size_6` layout mode icon group evenly at `8px` from top and right edges) |
| `SIDEBAR_WIDTH_REMS` | `15rem` (min `12rem`, max `22rem`) | `workspace.rs` | Resizable sidebar width bounds |
| `SIDEBAR_INSET_REMS` | `12/16 rem` (`12px`) | `chrome.rs` | Sidebar horizontal inset |
| `SIDEBAR_ROW_HEIGHT_REMS` | `30/16 rem` (`30px`) | `chrome.rs` | Sidebar row height (Files, Home, Settings) |
| `PANE_HEADER_REMS` | `30/16 rem` (`30px`) | `chrome.rs` | Split-document pane header, Diff header, and Commit diff header (sidebar headers use `h_8` = `2rem`) |
| `TAB_HEIGHT_REMS` | `35/16 rem` (`35px`) | `chrome.rs` | Multi-tab rows align to the bottom of the 40px title bar. Document tabs prefer `11.5rem` (minimum `6.75rem`), split tabs `18rem` (minimum `12rem`). Single tabs size to content up to `14rem` or `24rem` for a split. |
| `SPLIT_PANE_MIN_REMS` | `20rem` | `workspace.rs` | Minimum width per side-by-side document pane; each inner Editor/Preview column inside a paired split pane gets `SPLIT_PANE_MIN_REMS / 2` (`10rem`) |
| `SPLIT_PANE_MIN_HEIGHT_REMS` | `9rem` | `workspace.rs` | Minimum height per stacked document pane, including its header |
| `SINGLE_PANE_MIN_COLUMN_REMS` | `16rem` | `workspace.rs` | Minimum Editor/Preview column width in `LayoutMode::Split` when a single document pane is open |
| `EDITOR_MEASURE_CHARS` | `80` | `workspace.rs` | Readable line-length target in Editor |
| Status bar | `h_6` (`24px`), `px_4`, `gap_4` | `workspace.rs` | Bottom workspace footer |
| Settings sheet | Inner column `38..45.5rem` (`78%` of sheet), `pad_x` `1.25..2.25rem`, picker `11.5..15rem` | `settings.rs` | Responsive single-column settings layout |
| Settings shortcuts | Right-aligned `Kbd` per key, minimum width `22/16 rem`, medium weight, `input.border` outline, `foreground` at 88% | `settings.rs` | At 16px base, use 3px between simultaneous keys and 8px between sequential strokes; separate alternatives with a `/` (`muted.foreground` at 60%) and 6px (`gap_1p5`) on each side. Show Escape as Esc. |
| Quick Open palette | Width `36rem`, header `h_12` with `badge_radius` mode pill, up to `8` rows at `2.25rem` (file icons, semantic command icons, primary match highlight, `picker_kbd` shortcuts), recessed `min_h_9` footer via `chrome::picker_footer` | `palette.rs`, `chrome.rs` | Command / file / heading picker (`⌘K`) |
| Switch Folder picker | Width `36rem`, `24rem` max-height `Command` list with `file_icons::for_folder` icons, recessed `min_h_9` footer via `chrome::picker_footer` | `folder_switcher.rs`, `chrome.rs` | Recent and pinned folder picker (`⇧⌘P`) |
| Confirmation alerts | `chrome::style_alert_dialog` uses `popover`, `border`, and `FadeSlide`. Place the title and consequence on one left edge. Right-align ghost Cancel and the danger action. Use `24rem` width, `p_4` and `chrome::prompt_top` (24% of viewport height, minimum 4rem). Disk conflicts use `26rem` with a wrapping three-button footer. | `chrome.rs`, `workspace.rs`, `disk.rs` | Unsaved discard, delete/trash, disk conflict |
| New Folder dialog | Same prompt dimensions and surface. Align the title, destination and field. Right-align ghost Cancel (5rem) and primary Create (5.5rem) with an 8px gap at the default scale. | `chrome.rs`, `workspace.rs` | Create folder prompt |
| Image Viewer dialog | `chrome::style_dialog`: `popover` surface, `border`, `DialogEntrance::FadeSlide`, `w(60rem)`, `6%` viewport top offset, `tabular_nums` position counter | `chrome.rs`, `attachments.rs` | Full-size attachment viewer |
| Find bar | `w(29rem)`, `p_2`, `gap_1p5`, responsive wrapping for narrow panes, right-aligned `tabular_nums` count (`danger` on no results), `1px` `border` divider before Close, `secondary` Replace buttons | `find_bar.rs` | Top-right floating search/replace bar |
| Slash menu | Fixed system UI font (`chrome::label_size()` / `chrome::status_size()`), `17.5rem` command list with `30px` rows, `14px` semantic Lucide icons, right-aligned monospace `/command` tokens (primary highlight once 2+ chars match), hairline group divider, recessed `chrome::picker_footer` hints, and `13.5..18.5rem` preview card with recessed `chrome::picker_footer_bg` template container; `floating_surface_shadow` without double borders | `slash_menu.rs`, `slash_commands.rs` | Caret-anchored `/` insertion palette |

### Document splits

Drag a Markdown or HTML file from the sidebar or a document label from the tab strip. The nearest edge selects the axis. The pointer position relative to that axis’s saved divider selects the pane. The preview and drop share the same divider, constrained by the minimum pane size. It uses `drop_target`, a 1px `primary` outline at 50% opacity, a 5px inset and `theme.radius`. Horizontal and vertical dividers keep separate sizes.

A split keeps two labels in reading order. Each label has its own path tooltip, dirty dot and close button. Middle-clicking the label or its padding closes only that document. A dirty dot reveals Close on hover. The 30px pane headers keep Close visible and use medium foreground text for the focused document and muted text for the other. Closing one document expands its partner. Close Both Panes stays in the tab context menu.

### Motion

- **Tab strip** uses a critically damped spring with a 300ms response and 0.004 tolerance. The tabs and new-tab button move together and stay to the right of both the title bar controls and the visible sidebar edge.
- **Sidebar slide (`workspace.rs`):** `motion::Spring` — open `250ms`, close `210ms`, both with `epsilon = 0.004`. Sidebar content translates with `1.25rem` parallax and fades across progress `0.18..0.78`; `plane_shadow` peaks at midpoint (`4 * s * (1 - s)`).
- The eye button beside Folders toggles Home note previews. Hidden previews use the existing decorative paper lines. Folder names, counts and actions stay visible.
- Home folder cards count notes, drawings and HTML pages. Mixed folders show the total as documents. All three types contribute to the paper stack, and only Markdown supplies preview text.
- **Home folder cards (`home.rs`):** Damped 1D springs (`open` k=260 d=21, staggered `papers` k=320/230/170 d=21/18/15.5, press `dip` k=520 d=15). Respect reduced-motion / non-animated settlement.

## 6. Typography

### Chrome and Status Text

| Helper | Size | Usage |
|---|---|---|
| `chrome::label_size()` | `13/16 rem` (`13px`) | Tabs, sidebar rows, panel headers, settings rows, Find bar, Quick Open |
| `chrome::status_size()` | `12/16 rem` (`12px`) | Status bar, helper captions, metadata |
| `tabular_nums()` (`tnum`) | OpenType feature | Line/column counts, word counts, Mermaid zoom percentage, right-aligned table cells, footnote numbers |

### Editor and Preview Defaults (`crates/workspace/src/typography.rs`)

| Pane | Default Font | Default Size | Zoom Step & Range |
|---|---|---|---|
| Editor | System monospace (`.AppleSystemUIFontMonospaced` on macOS) | `14px` | `±2px`, `10px..32px` |
| Preview | System sans-serif (`System default`) | `17px` | `±2px`, `10px..32px` |

### Markdown Preview Scale and Block Rhythm (`crates/markdown_preview/src/blocks.rs`)

All preview metrics scale linearly by `font_scale = preview_size / 16.0`:

- **Reading measure:** `42rem * font_scale` (when readable line length is enabled).
- **Line height:** `1.68` for body paragraphs and lists; `1.54` for footnotes; `1.62` for code blocks; `1.5` for tables and front matter.
- **Paragraph / block bottom spacing:** `0.95rem * font_scale` (tightened inside continued lists and footnotes).

| Heading | Size (`* scale`) | Line Height | Weight | Top / Bottom Padding (`* scale`) |
|---|---|---|---|---|
| H1 | `1.75rem` | `1.22` | `700` (Bold) | `0.625rem` / `0.75rem` |
| H2 | `1.35rem` | `1.28` | `600` (Semibold) | `1.35rem` / `0.45rem` |
| H3 | `1.15rem` | `1.34` | `600` (Semibold) | `1.05rem` / `0.35rem` |
| H4 | `1.0625rem` | `1.38` | `600` (Semibold) | `0.85rem` / `0.3rem` |
| H5 | `1.0rem` | `1.40` | `500` (Medium) | `0.75rem` / `0.3rem` |
| H6 | `0.9375rem` (`muted_foreground`) | `1.40` | `500` (Medium) | `0.75rem` / `0.3rem` |

**Block conventions:**
- **Inline code:** Canvas-painted rounded chips (`0.32 * font_size`, min `4px` radius, clamped to half the chip width/height; `1.22 * font_size` height clamped to `0.86 * line_height`) behind `StyledText` inheriting the active preview font family and surrounding text color, with subtle `code_chip` fill, a `0.5px` `code_chip_border` hairline rim (preserved on top of `==highlights==`), and context-aware horizontal padding (`0.24 * font_size` beside whitespace or line edges, `0.09 * font_size` beside adjacent glyphs, clamped to avoid overlapping neighboring chips).
- **Code blocks:** `radius_lg`, `1px` `border`, `code_background`, `0.8125rem * scale` mono text. Language header is omitted when no language/status is present; copy button sits at `0.45` opacity and rises to `1.0` on card hover.
- **Blockquotes:** `3px` full-pill vertical bar (`quote_border`), `gap_3p5`, `quote_text`.
- **Callouts:** `radius_lg`, tinted surface (`7.5%` tone fill, `18%` tone border), semibold tone header with `small` icon (`Lightbulb` Tip, `CircleCheck` Success, `CircleQuestionMark` Question, `TriangleAlert` Warning, `CircleX` Danger, `Quote` Quote, `Info` Note).
- **Task checkboxes:** `16px` (`size_4`) rounded squares (`5px` radius), `primary` fill + `primary_foreground` check when done, `quote_border` outline (hover → `primary`) when open.
- **Tables:** `radius_lg`, `1px` `border`, `0.9rem * scale`, `table_head` semibold header, right-aligned cells use `tnum`.
- **Footnotes:** `0.875rem * scale`, short `4rem * scale` top rule above the first footnote (`note.starts_notes()`), `Georgia` fallback when the active font lacks superscript digits `⁰–⁹`.

## 7. Icons and Standard Controls

- **UI icons:** Use `gpui_kit::component::IconName` first, or register additional Lucide icons in `ExtraIcons` in `crates/workspace/src/lib.rs`.
- **File icons:** Hybrid SVG icon set in `crates/workspace/assets/file_icons/`, mapped in `crates/workspace/src/file_icons.rs`. Folders use layered macOS-style SVGs with closed/open states for the default Finder-blue folder and semantic folders (`assets`/`attachments`, `images`/`media`, `docs`/`notes`/`guides`, `archive`, `templates`). Files use Material Icon Theme (MIT) SVGs distinguishing Markdown, `README`, `CHANGELOG`, `.excalidraw`, `.html`/`.htm`, raster images, `.svg`, `.pdf`, audio, video, Word/Pages, spreadsheets/CSV, slides, and generic documents.
- **Icon buttons:** Use `chrome::icon_button` (with action tooltip) or `chrome::icon_control` (`small ghost size_6`, `small` icon, `muted_foreground` when inactive, `selected(current)` when active). For the title-bar layout mode switcher (`Editor`, `Split`, `Preview`), wrap `chrome::icon_button` with `chrome::flat_toggle_button` inside a trackless `gap_0p5` row (transparent at rest, `list_hover` + `foreground` on hover, flat `accent` fill + `foreground` when selected, no shadow).
- **Base components:** Compose UI from `gpui-kit` components (`gpui_kit::component::{Button, Clipboard, Command, Dialog, Diff, Empty, Input, Kbd, ListItem, Notification, PopupMenuItem, Select, Spinner, StatusBar, Switch, Textarea, TitleBar, Tooltip, Tree, h_resizable, resizable_panel}` and `gpui_kit::base::{Link, Tabs}`) rather than hand-building duplicates. Follow `.agents/skills/gpui-kit-design-guides/references/design-guides.md` for interaction states, overlays, and desktop copy.

## 8. Rules for Using and Extending Tokens

1. **No raw colors in UI crates.** Do not write hex literals, `rgb(...)`, or `hsla(...)` in `crates/workspace` or `crates/markdown_preview`. Add semantic tokens to both `Moonlit Light` and `Moonlit Dark` in `crates/workspace/themes/moonlit.json`, or derive transparent tints from `cx.theme()`.
2. **No ad-hoc shadows.** Always call a named shadow helper from `crates/workspace/src/chrome.rs`. If a new elevation level is genuinely needed, add a helper in `chrome.rs` with tuned light and dark recipes and document it in Section 4.
3. **Reuse chrome geometry constants.** Reference `chrome::label_size()`, `chrome::status_size()`, `chrome::SIDEBAR_*`, `chrome::TAB_HEIGHT_REMS`, `chrome::PANE_HEADER_REMS`, and `theme.radius` / `theme.radius_lg` instead of repeating pixel sizes.
4. **Keep this doc in sync.** Any PR that changes `moonlit.json`, `chrome.rs`, window chrome geometry, derived theme mappings (`blocks.rs`, `mermaid.rs`, `history.rs`), or preview block tokens must update `docs/design-system.md` in the same change and verify both Moonlit Light and Moonlit Dark.

## Native drawing tabs

Drawing tabs fill the document pane. A centered tool strip sits above the canvas with `1px` `border` dividers separating lock, selection/navigation (`Select`, `Pan`, `Lasso`), drawing tools, canvas objects/erase (`Sticky note`, `Frame`, `Insert image`, `Eraser`), and inspector/menu (`Style`, `Options`). Zoom sits at the lower left; history sits at the lower right and reveals Delete only while elements are selected. The strips use the theme’s popover surface, large radius and shared floating surface shadow. The selected tool uses the primary color with a 13% tint. Selection outlines and the live stroke preview use the same primary color. The drag selection rectangle uses a 10% primary fill. A multi-selection shows each element at 50% outline opacity and one solid outer outline. Square handles resize the selection. Round handles rotate shapes or edit line points. Smaller circles insert points. Alignment guides use the primary color and the eraser trail uses danger.

The palette opens only from the palette button. It sits below the tool strip at the right edge, uses the shared popover surface and floating shadow, and scrolls in short panes. Section labels use muted `chrome::status_size()` medium type, and discrete options (`Fill`, `Width`, `Stroke style`, `Opacity`) sit in segmented tracks (`tab_bar_segmented` in light, recessed `background` in dark) with `chrome::segment_shadow`. Escape, pressing the canvas or switching tools dismisses it. Selecting or dragging a shape keeps it closed.

Labels are edited directly on the canvas with a transparent background, no border or shadow, the drawing’s font, ink, alignment and line height, and the theme’s selection highlight. The field follows canvas zoom and leaves room for the caret. Dragging the text tool sets the wrap width. Enter inserts a line, Tab and Shift+Tab or Command+] and Command+[ adjust indentation, and Escape or Command+Enter commits the text.

The tool lock stays highlighted while a tool is set to repeat. Object snapping and grid snapping are mutually exclusive. The swatches represent saved document colors. The tool strip wraps in narrow panes. Both the overflow button and right-click open the same editing menu. Its Export submenu groups PNG and SVG above a divider and HTML, PDF and Word Document below it. Markdown drawing embeds accept a positive pixel width following a pipe in the alt text and stay within the preview column or exported page.

Drawing tabs use the grid spacing and major line interval saved in each document. The middle mouse button pans the canvas. Arrow keys move the selection by one grid unit, or one pixel with the grid off. Shift changes the step to one pixel with the grid on and five pixels with it off. Holding a key creates a single undo step.

While dragging, the selected artwork and its outline follow the same pointer offset. Only attached arrows and their labels redraw during motion. Dragging a frame previews the movement of its children and their connectors. Arrow labels wrap to the available width as endpoints move. Image imports wait for the current gesture to finish. Grid snapping discards collapsed shapes without adding an undo step.

Drawing text uses the glyph advances of the selected font. Canvas rendering and SVG imports share the same system fonts, Excalifont and Virgil. SVG exports embed subsets of the bundled fonts. Markdown previews refresh individual drawings when the referenced files change.

Drawing colors come from the document. The Excalidraw dark filter applies to the canvas and embedded previews. Exports preserve the original colors and background. HTML and PDF embed diagrams as SVG with text converted to paths. A single diagram in HTML can use the full window width. In a note, it fits the text column. Word uses high-resolution PNG pictures fitted to the printable area. All three formats preserve aspect ratios.

## Native HTML tabs

Local `.html` and `.htm` files open in Preview mode using a macOS `WKWebView` composited beneath GPUI's Metal layer via `NativeView` (`patches/gpui-series/0014-native-view.patch`), so floating dialogs, Quick Open, menus, and sidebars render cleanly over live webpages. Users can switch between Source (`⌘1`, tree-sitter HTML highlighting), Split (`⌘2`, debounced live preview), and Preview (`⌘3`) per HTML tab without changing their Markdown layout. Local asset reads are scoped to the open workspace folder (or parent directory), storage is non-persistent, external links open in the default browser, and `NSAppearance` follows Moonlit Light and Dark.
