//! Render Mermaid diagrams to raster-safe SVG using the editor's colors and font.

mod render;

use anyhow::Result;
use merman::theme::{Appearance, ThemeCompiler, ThemeSelection};
use serde::Serialize;

pub use render::{RenderedSvg, render_to_svg};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MermaidColor {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl MermaidColor {
    pub const fn rgb(hex: u32) -> Self {
        Self {
            r: ((hex >> 16) & 0xff) as u8,
            g: ((hex >> 8) & 0xff) as u8,
            b: (hex & 0xff) as u8,
            a: 0xff,
        }
    }

    pub fn from_rgba_f32(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self {
            r: (r.clamp(0.0, 1.0) * 255.0).round() as u8,
            g: (g.clamp(0.0, 1.0) * 255.0).round() as u8,
            b: (b.clamp(0.0, 1.0) * 255.0).round() as u8,
            a: (a.clamp(0.0, 1.0) * 255.0).round() as u8,
        }
    }
}

impl Serialize for MermaidColor {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let hex = format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a);
        serializer.serialize_str(&hex)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MermaidTheme {
    pub dark_mode: bool,
    pub font_family: String,
    pub background: MermaidColor,
    pub surface: MermaidColor,
    pub container: MermaidColor,
    pub border: MermaidColor,
    pub text: MermaidColor,
    pub warning: MermaidColor,
    pub error: MermaidColor,
    pub accents: [MermaidColor; 8],
}

impl MermaidTheme {
    fn selection(&self) -> Result<ThemeSelection> {
        let appearance = if self.dark_mode {
            Appearance::Dark
        } else {
            Appearance::Light
        };
        // Theme v2 accepts up to eight family names, each at most 64 characters.
        let mut fonts: Vec<_> = self
            .font_family
            .split(',')
            .map(|name| name.trim().trim_matches(['"', '\'']))
            .filter(|name| {
                !name.is_empty()
                    && name.chars().count() <= 64
                    && !name.chars().any(char::is_control)
            })
            .take(7)
            .collect();
        if fonts.is_empty() {
            fonts.push("system-ui");
        }
        fonts.push("sans-serif");

        let document = serde_json::json!({
            "schema_version": 2,
            "seed": {
                "canvas": self.background,
                "surface": self.surface,
                "ink": self.text,
                "accent": self.accents[0],
                "warn": self.warning,
                "danger": self.error,
            },
            "roles": {
                "surface.node": self.surface,
                "surface.container": self.container,
                "stroke.border": self.border,
                "text.primary": self.text,
            },
            "typography": {
                "sans": fonts,
                "code_family": "sans",
                "base_size_px": 16,
                "title_weight": 700,
            },
            "form": { "edge_label_bg": "canvas" },
            "appearances": {
                (appearance.as_str()): {
                    "data": { "ink": self.accents, "fill": self.accents, "fill_ink": "auto" },
                },
            },
            "overrides": [{
                "families": ["flowchart", "state", "mindmap", "block", "architecture", "kanban"],
                "node_ordinal_palette": true,
            }],
        });
        let theme = ThemeCompiler::new()
            .with_auto_fix_contrast(true)
            .compile(&serde_json::from_value(document)?, Some(appearance))?;
        Ok(ThemeSelection::compiled(theme))
    }
}

#[cfg(test)]
impl Default for MermaidTheme {
    fn default() -> Self {
        Self {
            dark_mode: false,
            font_family: "sans-serif".to_string(),
            background: MermaidColor::rgb(0xffffff),
            surface: MermaidColor::rgb(0xf8fafc),
            container: MermaidColor::rgb(0xf1f5f9),
            border: MermaidColor::rgb(0x94a3b8),
            text: MermaidColor::rgb(0x0f172a),
            warning: MermaidColor::rgb(0xb45309),
            error: MermaidColor::rgb(0xdc2626),
            accents: [
                0x2563eb, 0x7c3aed, 0x0891b2, 0xb45309, 0x059669, 0xdb2777, 0x475569, 0xdc2626,
            ]
            .map(MermaidColor::rgb),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resvg::usvg;

    fn parse_svg(svg: &str) -> usvg::Tree {
        usvg::Tree::from_str(svg, render::usvg_options()).expect("rendered SVG failed to parse")
    }

    #[test]
    fn renders_flowchart_to_raster_safe_svg() {
        let source = "flowchart LR\n    A[Start] --> B{Decision}\n    B -->|Yes| C[Done]\n    B -->|No| D[Retry]";
        let rendered = render_to_svg(source, &MermaidTheme::default()).expect("render failed");
        assert!(!rendered.svg.contains("<foreignObject"));
        let tree = parse_svg(&rendered.svg);
        assert!(tree.size().width() > 0.0);
        assert!(tree.size().height() > 0.0);
        let (w, h) = rendered.size.expect("expected SVG logical dimensions");
        assert!((w - tree.size().width()).abs() < 1.0);
        assert!((h - tree.size().height()).abs() < 1.0);
    }

    #[test]
    fn renders_sequence_diagram_without_css_animations() {
        let source = "sequenceDiagram\n    Alice->>Bob: Hello\n    Bob-->>Alice: Hi";
        let rendered = render_to_svg(source, &MermaidTheme::default()).expect("render failed");
        assert!(!rendered.svg.contains("@keyframes"));
        assert!(!rendered.svg.contains(":root"));
        let tree = parse_svg(&rendered.svg);
        assert!(tree.root().has_children());
        let (w, h) = rendered.size.expect("expected SVG logical dimensions");
        assert!((w - tree.size().width()).abs() < 1.0);
        assert!((h - tree.size().height()).abs() < 1.0);
    }

    #[test]
    fn renders_class_and_mindmap_in_dark_mode() {
        let theme = MermaidTheme {
            dark_mode: true,
            background: MermaidColor::rgb(0x18181b),
            surface: MermaidColor::rgb(0x27272a),
            container: MermaidColor::rgb(0x202023),
            border: MermaidColor::rgb(0x3f3f46),
            text: MermaidColor::rgb(0xf4f4f5),
            ..MermaidTheme::default()
        };
        let class_rendered = render_to_svg(
            "classDiagram\n    class User {\n        +String name\n    }",
            &theme,
        )
        .expect("class diagram render failed");
        assert!(!class_rendered.svg.contains("<foreignObject"));
        let class_tree = parse_svg(&class_rendered.svg);
        let (cw, ch) = class_rendered.size.expect("class SVG dimensions");
        assert!((cw - class_tree.size().width()).abs() < 1.0);
        assert!((ch - class_tree.size().height()).abs() < 1.0);

        let mindmap_rendered = render_to_svg(
            "mindmap\n    root((App))\n        Editor\n        Preview",
            &theme,
        )
        .expect("mindmap render failed");
        let mindmap_tree = parse_svg(&mindmap_rendered.svg);
        let (mw, mh) = mindmap_rendered.size.expect("mindmap SVG dimensions");
        assert!((mw - mindmap_tree.size().width()).abs() < 1.0);
        assert!((mh - mindmap_tree.size().height()).abs() < 1.0);
    }

    #[test]
    fn rejects_empty_input() {
        assert!(render_to_svg("", &MermaidTheme::default()).is_err());
    }
}
