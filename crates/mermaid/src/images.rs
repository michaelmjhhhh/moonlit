use std::borrow::Cow;
use std::collections::HashMap;

use merman::svg::{RenderError, RenderResult, SvgPostprocessContext, SvgPostprocessor};
use resvg::usvg::roxmltree;

// EXTERNAL(svg): Resolve image nodes before ResvgSafe removes external references. Its final validation still runs.
pub(super) struct InlineImages<F>(pub F);

impl<F: Fn(&str) -> Option<String> + Send + Sync> SvgPostprocessor for InlineImages<F> {
    fn name(&self) -> &'static str {
        "moonlit-inline-images"
    }

    fn process<'a>(
        &self,
        svg: Cow<'a, str>,
        _ctx: &SvgPostprocessContext<'_>,
    ) -> RenderResult<Cow<'a, str>> {
        if !svg.contains("<image") && !svg.contains("<img") {
            return Ok(svg);
        }
        let error =
            || RenderError::svg_postprocess(self.name(), "Could not include the diagram image");
        let doc = roxmltree::Document::parse(&svg).map_err(|_| error())?;
        if doc.descendants().any(|n| n.has_tag_name("img")) {
            return Err(error());
        }
        let mut images = HashMap::new();
        let mut out = String::new();
        let mut start = 0;
        for image in doc.descendants().filter(|n| n.has_tag_name("image")) {
            let href = image
                .attributes()
                .find(|a| a.name() == "href")
                .ok_or_else(error)?;
            let url = href.value();
            let data = images
                .entry(url)
                .or_insert_with(|| (self.0)(url))
                .as_deref()
                .ok_or_else(error)?;
            let range = href.range_value();
            if out
                .len()
                .saturating_add(range.start - start)
                .saturating_add(data.len())
                > 32 * 1024 * 1024
            {
                return Err(error());
            }
            out.push_str(&svg[start..range.start]);
            out.push_str(data);
            start = range.end;
        }
        out.push_str(&svg[start..]);
        Ok(Cow::Owned(out))
    }
}
