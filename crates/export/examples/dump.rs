use std::path::Path;

use export::{Destination, Document, ExportFormat, ExportSource, ExportStyle};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let [_, input, out, ..] = args.as_slice() else {
        anyhow::bail!(
            "Expected a Markdown or Excalidraw file, output stem and optional Moonlit executable"
        );
    };
    let input = Path::new(input);
    let text = std::fs::read_to_string(input)?;
    let title = input.file_stem().unwrap_or_default().to_string_lossy();
    let drawing;
    let document = if board::is_board(input) {
        drawing = board::Drawing::parse(&text).map_err(anyhow::Error::msg)?;
        Document::Drawing {
            drawing: &drawing,
            title: &title,
        }
    } else {
        Document::Markdown(ExportSource {
            markdown: &text,
            title: &title,
            base_dir: input.parent(),
        })
    };
    let style = ExportStyle {
        text_font: std::env::var("TEXT_FONT").ok(),
        code_font: std::env::var("CODE_FONT").ok(),
        ..ExportStyle::default()
    };
    for format in [ExportFormat::Html, ExportFormat::Docx] {
        let ext = format.extension();
        let destination = Destination::selected(format!("{out}.{ext}").into(), ext);
        let warnings = export::export_document(format, document, &style, &destination)?;
        if let Some(message) = warnings.message() {
            eprintln!("{message}");
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(moonlit) = args.get(3) {
        export::pdf::export(
            document,
            &style,
            format!("{out}.pdf").as_ref(),
            moonlit.as_ref(),
        )?;
    }
    Ok(())
}
