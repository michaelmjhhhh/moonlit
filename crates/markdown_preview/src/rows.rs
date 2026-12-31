use std::hash::{BuildHasher as _, Hash as _, Hasher as _};
use std::ops::Range;

use foldhash::HashMap;
use foldhash::quality::FixedState;
use markdown::{Block, BlockKind, MarkdownDocument};

const LIST_CHUNK_THRESHOLD: usize = 64;
const LIST_CHUNK_ITEMS: usize = 16;

#[derive(Clone)]
struct Row {
    block_ix: usize,
    items: Option<Range<usize>>,
    source_range: Range<usize>,
    fingerprint: u64,
    id: u64,
}

#[derive(Clone, Default)]
pub(crate) struct PreviewRows {
    expanded: Option<Vec<Row>>,
}

fn list_needs_chunking(block: &Block) -> bool {
    matches!(block.kind(), BlockKind::List(list) if list.items().len() > LIST_CHUNK_THRESHOLD)
}

fn push_block_rows(block_ix: usize, block: &Block, out: &mut Vec<Row>) {
    if let BlockKind::List(list) = block.kind() {
        let item_count = list.items().len();
        let block_start = block.source_range().start;
        for start in (0..item_count).step_by(LIST_CHUNK_ITEMS) {
            let end = (start + LIST_CHUNK_ITEMS).min(item_count);
            let source_start = if start == 0 {
                block_start
            } else {
                list.items()[start].source_range_in(block_start).start
            };
            let source_end = if end == item_count {
                block.source_range().end
            } else {
                list.items()[end].source_range_in(block_start).start
            };
            let mut hasher = FixedState::default().build_hasher();
            "list-chunk".hash(&mut hasher);
            list.start()
                .map(|number| number + start as u64)
                .hash(&mut hasher);
            list.items()[start..end].hash(&mut hasher);
            (end == item_count).hash(&mut hasher);
            let fingerprint = hasher.finish();
            out.push(Row {
                block_ix,
                items: Some(start..end),
                source_range: source_start..source_end,
                fingerprint,
                id: 0,
            });
        }
    } else {
        out.push(Row {
            block_ix,
            items: None,
            source_range: block.source_range(),
            fingerprint: block.fingerprint(),
            id: block.id().as_u64(),
        });
    }
}

fn assign_list_chunk_ids(rows: &mut [Row], affected_fps: Option<&[u64]>) {
    let mut occurrences = HashMap::<u64, u64>::default();
    for row in rows {
        if row.items.is_none() {
            continue;
        }
        if let Some(fps) = affected_fps
            && fps.binary_search(&row.fingerprint).is_err()
        {
            continue;
        }
        let occurrence = occurrences.entry(row.fingerprint).or_default();
        row.id = FixedState::default().hash_one((row.fingerprint, *occurrence));
        *occurrence += 1;
    }
}

fn narrow_fingerprint_range_by(
    old_start: usize,
    old_len: usize,
    old_fp: impl Fn(usize) -> u64,
    new_start: usize,
    new_len: usize,
    new_fp: impl Fn(usize) -> u64,
) -> Option<(Range<usize>, Range<usize>)> {
    let shared = old_len.min(new_len);
    let prefix = (0..shared)
        .take_while(|&ix| old_fp(ix) == new_fp(ix))
        .count();
    if prefix == old_len && prefix == new_len {
        return None;
    }
    let suffix = (0..shared - prefix)
        .take_while(|&ix| old_fp(old_len - ix - 1) == new_fp(new_len - ix - 1))
        .count();
    Some((
        old_start + prefix..old_start + old_len - suffix,
        new_start + prefix..new_start + new_len - suffix,
    ))
}

fn narrow_fingerprint_range(
    old_start: usize,
    old_fps: &[u64],
    new_start: usize,
    new_fps: &[u64],
) -> Option<(Range<usize>, Range<usize>)> {
    narrow_fingerprint_range_by(
        old_start,
        old_fps.len(),
        |ix| old_fps[ix],
        new_start,
        new_fps.len(),
        |ix| new_fps[ix],
    )
}

impl PreviewRows {
    pub(crate) fn new(document: &MarkdownDocument, keep_chunking: bool) -> Self {
        if !keep_chunking && !document.blocks().iter().any(list_needs_chunking) {
            return Self::default();
        }

        let mut rows = Vec::with_capacity(document.blocks().len());
        for (block_ix, block) in document.blocks().iter().enumerate() {
            push_block_rows(block_ix, block, &mut rows);
        }
        assign_list_chunk_ids(&mut rows, None);
        Self {
            expanded: Some(rows),
        }
    }

    pub(crate) fn update_incremental(
        &mut self,
        old_block_fingerprints: &[u64],
        old_blocks: Range<usize>,
        new_blocks: Range<usize>,
        byte_delta: isize,
        document: &MarkdownDocument,
        keep_chunking: bool,
    ) -> Option<(Range<usize>, Range<usize>)> {
        let Some(rows) = &mut self.expanded else {
            if !keep_chunking
                && !document.blocks()[new_blocks.clone()]
                    .iter()
                    .any(list_needs_chunking)
            {
                let new_slice = &document.blocks()[new_blocks.clone()];
                return narrow_fingerprint_range_by(
                    old_blocks.start,
                    old_block_fingerprints.len(),
                    |ix| old_block_fingerprints[ix],
                    new_blocks.start,
                    new_slice.len(),
                    |ix| new_slice[ix].fingerprint(),
                );
            }
            let old_count = document.blocks().len() + old_blocks.len() - new_blocks.len();
            *self = Self::new(document, true);
            let new_count = self.len(document);
            return Some((0..old_count, 0..new_count));
        };

        let row_start = rows.partition_point(|row| row.block_ix < old_blocks.start);
        let row_end = rows.partition_point(|row| row.block_ix < old_blocks.end);

        let mut old_row_fps = Vec::with_capacity(row_end - row_start);
        let mut affected_chunk_fps = Vec::new();
        for row in &rows[row_start..row_end] {
            old_row_fps.push(row.fingerprint);
            if row.items.is_some() {
                affected_chunk_fps.push(row.fingerprint);
            }
        }

        let mut replacement = Vec::with_capacity(new_blocks.len());
        for block_ix in new_blocks.clone() {
            push_block_rows(block_ix, &document.blocks()[block_ix], &mut replacement);
        }
        let mut new_row_fps = Vec::with_capacity(replacement.len());
        for row in &replacement {
            new_row_fps.push(row.fingerprint);
            if row.items.is_some() {
                affected_chunk_fps.push(row.fingerprint);
            }
        }

        let block_delta = new_blocks.len() as isize - old_blocks.len() as isize;
        let replacement_len = replacement.len();
        let new_row_end = row_start + replacement_len;
        if row_end - row_start == replacement_len {
            for (dst, src) in rows[row_start..row_end].iter_mut().zip(replacement) {
                *dst = src;
            }
        } else {
            rows.splice(row_start..row_end, replacement);
        }

        if block_delta != 0 || byte_delta != 0 {
            for row in &mut rows[new_row_end..] {
                row.block_ix = (row.block_ix as isize + block_delta) as usize;
                row.source_range = (row.source_range.start as isize + byte_delta) as usize
                    ..(row.source_range.end as isize + byte_delta) as usize;
            }
        }

        if !affected_chunk_fps.is_empty() {
            affected_chunk_fps.sort_unstable();
            affected_chunk_fps.dedup();
            assign_list_chunk_ids(rows, Some(&affected_chunk_fps));
        }

        narrow_fingerprint_range(row_start, &old_row_fps, row_start, &new_row_fps)
    }

    pub(crate) fn is_expanded(&self) -> bool {
        self.expanded.is_some()
    }

    pub(crate) fn len(&self, document: &MarkdownDocument) -> usize {
        self.expanded
            .as_ref()
            .map_or(document.blocks().len(), Vec::len)
    }

    pub(crate) fn block_ix(&self, row_ix: usize) -> usize {
        self.expanded
            .as_ref()
            .map_or(row_ix, |rows| rows[row_ix].block_ix)
    }

    pub(crate) fn list_items(&self, row_ix: usize) -> Option<Range<usize>> {
        self.expanded
            .as_ref()
            .and_then(|rows| rows[row_ix].items.clone())
    }

    pub(crate) fn id(&self, row_ix: usize, document: &MarkdownDocument) -> u64 {
        match &self.expanded {
            Some(rows) => {
                let row = &rows[row_ix];
                if row.items.is_some() {
                    row.id
                } else {
                    document.blocks()[row.block_ix].id().as_u64()
                }
            }
            None => document.blocks()[row_ix].id().as_u64(),
        }
    }

    pub(crate) fn source_range(&self, row_ix: usize, document: &MarkdownDocument) -> Range<usize> {
        self.expanded.as_ref().map_or_else(
            || document.blocks()[row_ix].source_range(),
            |rows| rows[row_ix].source_range.clone(),
        )
    }

    pub(crate) fn row_for_offset(
        &self,
        offset: usize,
        document: &MarkdownDocument,
    ) -> Option<usize> {
        if let Some(rows) = &self.expanded {
            if rows.is_empty() {
                return None;
            }
            Some(
                rows.partition_point(|row| row.source_range.start <= offset)
                    .saturating_sub(1),
            )
        } else {
            document.block_ix_for_offset(offset)
        }
    }

    pub(crate) fn row_for_id(&self, id: u64, document: &MarkdownDocument) -> Option<usize> {
        (0..self.len(document)).find(|&ix| self.id(ix, document) == id)
    }

    fn fingerprint(&self, row_ix: usize, document: &MarkdownDocument) -> u64 {
        self.expanded.as_ref().map_or_else(
            || document.blocks()[row_ix].fingerprint(),
            |rows| rows[row_ix].fingerprint,
        )
    }

    pub(crate) fn changed_range(
        &self,
        document: &MarkdownDocument,
        next: &Self,
        next_document: &MarkdownDocument,
    ) -> Option<(Range<usize>, Range<usize>)> {
        let old_count = self.len(document);
        let new_count = next.len(next_document);
        let shared_count = old_count.min(new_count);
        let prefix = (0..shared_count)
            .take_while(|&ix| self.fingerprint(ix, document) == next.fingerprint(ix, next_document))
            .count();
        if prefix == old_count && prefix == new_count {
            return None;
        }
        let suffix = (0..shared_count - prefix)
            .take_while(|&ix| {
                self.fingerprint(old_count - ix - 1, document)
                    == next.fingerprint(new_count - ix - 1, next_document)
            })
            .count();
        Some((prefix..old_count - suffix, prefix..new_count - suffix))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_expanded_rows_match_full_rebuild() {
        let mut source = String::from("# Title\n\nIntro paragraph.\n\n");
        for i in 0..80 {
            source.push_str(&format!("- item {i}\n"));
        }
        source.push_str("\nTail paragraph.\n");

        let mut doc = MarkdownDocument::parse(&source);
        let mut rows = PreviewRows::new(&doc, false);
        assert!(rows.is_expanded());

        for edited in [
            source.replace("Intro paragraph.", "Intro edited paragraph."),
            source.replace("Intro paragraph.", "Intro one.\n\nIntro two."),
            source.replace("- item 20", "- item 20 edited"),
            source.replace("Tail paragraph.", "Tail edited."),
        ] {
            let mut inc_doc = doc.clone();
            let mut inc_rows = rows.clone();
            let (edit_old, edit_new) = markdown::diff_ranges(&source, &edited).unwrap();
            let plan = inc_doc
                .plan_incremental_update(
                    edit_old,
                    edit_new,
                    source.len(),
                    edited.len(),
                    None,
                    |r| source[r].to_string(),
                    |r| edited[r].to_string(),
                )
                .unwrap();
            let old_fps: Vec<u64> = inc_doc.blocks()[plan.old_blocks()]
                .iter()
                .map(Block::fingerprint)
                .collect();
            let byte_delta = plan.byte_delta();
            let commit = inc_doc.apply_incremental_in_place(plan);
            let changed = inc_rows.update_incremental(
                &old_fps,
                commit.old_blocks,
                commit.new_blocks,
                byte_delta,
                &inc_doc,
                true,
            );
            assert!(changed.is_some());
            let full_doc = MarkdownDocument::parse(&edited);
            let full_rows = PreviewRows::new(&full_doc, true);
            assert_eq!(inc_rows.len(&inc_doc), full_rows.len(&full_doc));
            for ix in 0..full_rows.len(&full_doc) {
                assert_eq!(inc_rows.block_ix(ix), full_rows.block_ix(ix));
                assert_eq!(inc_rows.list_items(ix), full_rows.list_items(ix));
                assert_eq!(
                    inc_rows.source_range(ix, &inc_doc),
                    full_rows.source_range(ix, &full_doc)
                );
                assert_eq!(inc_rows.id(ix, &inc_doc), full_rows.id(ix, &full_doc));
                assert_eq!(
                    inc_rows.fingerprint(ix, &inc_doc),
                    full_rows.fingerprint(ix, &full_doc)
                );
            }
            doc = full_doc;
            rows = full_rows;
            source = edited;
        }
    }
}
