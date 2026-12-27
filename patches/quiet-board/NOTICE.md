# Moonlit drawing engine

Adapted from [Quiet MD](https://github.com/s1dashu/quiet-md/tree/3dfcda41ac218eb246b3f60d8e014aa1f4f4d15e/crates/core/src) by s1dashu. Moonlit uses a subset of the Rust model, geometry, editor actions, clipboard, snapping, selection tools, image helpers and SVG renderer. This includes the viewport, grid, text editing, selection, frame, flip, wrap and style actions. Moonlit trims dependencies and serialization helpers, makes the duplicate offset configurable and detaches connectors when erasing frame contents. Keyboard movement in `drag.rs` is adapted from [Quiet MD’s board key handlers](https://github.com/s1dashu/quiet-md/blob/3dfcda41ac218eb246b3f60d8e014aa1f4f4d15e/src/board/keys.rs). Imported image data is embedded in the drawing.

MIT License

Copyright (c) 2026 s1dashu

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Ported source

Quiet MD credits the following upstream projects in its [third-party notices](https://github.com/s1dashu/quiet-md/blob/3dfcda41ac218eb246b3f60d8e014aa1f4f4d15e/THIRD_PARTY.md#ported-source). The table describes the original port. Moonlit uses its own GPUI view and file integration.

| Project | Version | License | Port |
|---|---|---|---|
| [Excalidraw](https://github.com/excalidraw/excalidraw) | `3a317b5` (0.18.0) | MIT | Element model, geometry, editing algorithms, undo, clipboard and file formats, tools and UI logic |
| [rough.js](https://github.com/rough-stuff/rough) | 4.6.4 | MIT (Preet Shihn) | `rough/` generation, sketch strokes and all fill methods, plus Park–Miller RNG in `random.rs` |
| [hachure-fill](https://github.com/pshihn/hachure-fill) | 0.5.2 | MIT (Preet Shihn) | Scanlines in `rough/fillers.rs` |
| [points-on-curve](https://github.com/pshihn/bezier-points) | 0.2.0 / 1.0.1 | MIT (Preet Shihn) | Bézier sampling and simplification in `rough/curve.rs` |
| [points-on-path](https://github.com/pshihn/points-on-path) | 0.2.1 | MIT (Preet Shihn) | Path sampling in `rough/path_data.rs` |
| [path-data-parser](https://github.com/pshihn/path-data-parser) | 0.1.0 | MIT (Preet Shihn) | SVG path parsing and normalization in `rough/path_data.rs` |
| [perfect-freehand](https://github.com/steveruizok/perfect-freehand) | 1.2.0 | MIT (Steve Ruiz) | Stroke outlines in `freehand.rs` |
| [fractional-indexing](https://github.com/rocicorp/fractional-indexing) (via Excalidraw's bundled copy) | — | CC0 | `fractional_index.rs` (also the 数据表's row order, `table/order.rs`) |
| [nanoid](https://github.com/ai/nanoid) | — | MIT (Andrey Sitnik) | ID alphabet only, in `random.rs` |

Excalidraw license notice:

```
MIT License

Copyright (c) 2020 Excalidraw

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

rough.js, hachure-fill, points-on-curve, points-on-path, path-data-parser, perfect-freehand and nanoid use the same MIT terms. Copyright holders are listed in the table.

## Fonts

Excalifont and Virgil are bundled under the SIL Open Font License. See Board-Fonts.txt (OFL.txt in the source tree).
