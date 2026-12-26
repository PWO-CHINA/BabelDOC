//! Serial paragraph construction. Selections preserve source-object identity.
use super::paragraph_finder_inputs::{DebugIdSource, ParagraphFinderInputs};
use super::tree_metrics::*;
use crate::shared::layout_helper::{
    self as lh, HEIGHT_NOT_USFUL_CHAR_IN_CHAR, Layout, LayoutIndex, SPACE_REGEX, UnicodePart,
};
use crate::shared::style::{INDIGO, PaletteColor, WHITE};
use crate::{StageContext, StageError};
use babeldoc_il_types::{Box as B, PdfCharacter};
use babeldoc_ir_core::{self as ir, Cursor, ParagraphFinderView, TreeView, types};
use log::{error, warn};
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;
type View<'a> = TreeView<'a, ParagraphFinderView>;
type P = Cursor<types::PdfParagraph>;
type C = Cursor<types::PdfCharacter>;
type Co = Cursor<types::PdfParagraphComposition>;
type Page = Cursor<types::Page>;
const LOG_TARGET: &str = "babeldoc.format.pdf.document_il.midend.paragraph_finder";
static CID_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\(cid:\d+\)$").expect("literal CID regex"));
static DOTS_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\.{20,}").expect("literal dots regex"));
static REFERENCE_YEAR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(?:18|19|20)\d{2}[a-z]?\b").expect("literal reference year regex")
});
static REFERENCE_AUTHOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i:\bet\s+al\.)|\p{Lu}[\p{L}'’.-]{1,50},\s*(?:\p{Lu}\.\s*){1,4}|(?:\p{Lu}\.\s*){1,4}[\p{L}'’-]{2,}")
        .expect("literal reference author regex")
});
static REFERENCE_VOLUME_PAGES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b\d{1,4}\s*[,(:]\s*\d").expect("literal reference volume regex")
});
static REFERENCE_PAGES_DOI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*\d{1,5}\s*[-–—]\s*\d{1,5}\.\s+doi:10\.\d{4,9}/\S+\s*$")
        .expect("literal reference pages and DOI regex")
});
static NUMBERED_PUBLICATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"^(?:\d{1,4}[.)]|\[\d{1,4}\])\s+\p{Lu}[\p{L}'’.-]+,\s*(?:\p{Lu}\.\s*){1,4}",
        r"[^.]+\.\s+\p{Lu}[\p{L}\p{M}\s.&'’()-]{1,120}\s+\d{1,4}\s*[, :]\s*\d+\s*[-–—]\s*\d+",
        r"\s+\((?:18|19|20)\d{2}[a-z]?\)\.\s*(?:(?i:doi:10\.)\d{4,9}/\S+\s*)?$",
    )).expect("literal numbered publication regex")
});
static AUTHOR_YEAR_PUBLICATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)\b(?:18|19|20)\d{2}[a-z]?\)\.\s*.{8,}?\.\s+\p{L}[\p{L}\p{M}\s.&'’()-]{1,120}?\s+\d{1,4}(?:\s*\(\d+\))?\s*[, :]\s*\d+\s*[-–—]\s*\d+\s*\.?")
        .expect("literal author-year publication regex")
});
static REFERENCE_TERMINAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(?:18|19|20)\d{2}[a-z]?\)\.\s*").expect("literal reference terminal regex")
});
fn median(xs: &[f64]) -> f64 {
    match xs.len() {
        0 => 0.,
        n if n % 2 == 1 => xs[n / 2],
        n => (xs[n / 2 - 1] + xs[n / 2]) / 2.,
    }
}
fn python_space(c: char) -> bool {
    matches!(c as u32,0x09..=0x0d|0x1c..=0x20|0x85|0xa0|0x1680|0x2000..=0x200a|0x2028..=0x2029|0x202f|0x205f|0x3000)
}
fn space(s: &str) -> bool {
    !s.is_empty() && s.chars().all(python_space)
}
fn id(ids: &mut dyn DebugIdSource) -> Result<String, StageError> {
    let id = ids.next_id()?;
    if id.len() != 5
        || !id
            .chars()
            .all(|c| "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz".contains(c))
    {
        return Err(StageError::failed(
            "injected debug ID must be five Base58 characters",
        ));
    }
    Ok(id)
}
fn chars(c: &Co, v: &View<'_>) -> Result<Vec<C>, StageError> {
    if let Some(l) = c.pdf_line(v)? {
        Ok(l.pdf_character_iter(v)?.collect::<Result<Vec<_>, _>>()?)
    } else if let Some(f) = c.pdf_formula(v)? {
        Ok(f.pdf_character_iter(v)?.collect::<Result<Vec<_>, _>>()?)
    } else if let Some(s) = c.pdf_same_style_characters(v)? {
        Ok(s.pdf_character_iter(v)?.collect::<Result<Vec<_>, _>>()?)
    } else if let Some(ch) = c.pdf_character(v)? {
        Ok(vec![ch])
    } else {
        Ok(vec![])
    }
}
fn all_chars(p: &P, v: &View<'_>) -> Result<Vec<C>, StageError> {
    let mut out = vec![];
    for composition in p.pdf_paragraph_composition_iter(v)? {
        let c = composition?;
        out.extend(chars(&c, v)?);
    }
    Ok(out)
}
fn text_chars(cs: &[C], v: &View<'_>) -> Result<String, StageError> {
    let mut out = String::new();
    for c in cs {
        out.push_str(c.char_unicode(v)?.as_deref().unwrap_or(""));
    }
    Ok(out)
}
fn text_chars_iter(
    characters: impl Iterator<Item = Result<C, ir::AccessError>>,
    v: &View<'_>,
) -> Result<String, StageError> {
    let mut out = String::new();
    for character in characters {
        out.push_str(character?.char_unicode(v)?.as_deref().unwrap_or(""));
    }
    Ok(out)
}
fn update(p: &P, v: &mut View<'_>, unicode: bool) -> Result<(), StageError> {
    if p.pdf_paragraph_composition_len(v)? == 0 {
        return Ok(());
    }
    let mut cs = vec![];
    for c in p.pdf_paragraph_composition_iter(v)? {
        let c = c?;
        if c.pdf_line(v)?.is_some() || c.pdf_formula(v)?.is_some() || c.pdf_character(v)?.is_some()
        {
            cs.extend(chars(&c, v)?);
        } else if c.pdf_same_style_unicode_characters(v)?.is_none() {
            error!(target:LOG_TARGET,"Unexpected composition type in PdfParagraphComposition. This type only appears in the IL after the translation is completed.");
        }
    }
    if cs.is_empty() {
        return Ok(());
    }
    if unicode {
        let values = cs
            .iter()
            .map(|c| character(c, v))
            .collect::<Result<Vec<_>, _>>()?;
        let txt = lh::get_char_unicode_string(
            &values
                .iter()
                .map(UnicodePart::Character)
                .collect::<Vec<_>>(),
        )?;
        p.set_unicode(v, Some(txt))?;
    }
    let b = union(
        &cs.iter()
            .map(|c| visual(c, v))
            .collect::<Result<Vec<_>, _>>()?,
    )?;
    let first = cs.first().unwrap();
    let x = need(b.x, "box.x")?;
    p.set_vertical(v, first.vertical(v)?)?;
    p.set_xobj_id(v, first.xobj_id(v)?)?;
    let indent = if let Some(l) = p.pdf_paragraph_composition_at(v, 0)?.pdf_line(v)? {
        match l.pdf_character_iter(v)?.next().transpose()? {
            Some(c) => need(visual(&c, v)?.x, "box.x")? - x > 1.,
            None => false,
        }
    } else {
        false
    };
    p.set_first_line_indent(v, Some(indent))?;
    p.set_box(v, Some(box_value(b)))?;
    Ok(())
}
fn line(
    cs: &[C],
    v: &mut View<'_>,
) -> Result<ir::FieldValue<types::PdfParagraphComposition>, StageError> {
    let b = union(
        &cs.iter()
            .map(|c| visual(c, v))
            .collect::<Result<Vec<_>, _>>()?,
    )?;
    let values = cs
        .iter()
        .map(|c| c.share(v).map_err(StageError::from))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ir::PdfParagraphCompositionInit {
        pdf_line: Some(
            ir::PdfLineInit {
                r#box: Some(box_value(b)),
                pdf_character: values,
                ..Default::default()
            }
            .into_value(),
        ),
        ..Default::default()
    }
    .into_value())
}
fn plain_reading_character(character: &PdfCharacter) -> bool {
    let Some(text) = character.char_unicode.as_deref() else { return false; };
    !text.is_empty()
        && text.chars().all(|ch| {
            ch.is_ascii_alphanumeric()
                || ch.is_ascii_whitespace()
                || matches!(ch, ',' | '.' | ';' | ':' | '-' | '\'' | '"' | '(' | ')' | '/' | '&' | '©' | '–' | '—' | '’')
                || ('\u{00c0}'..='\u{024f}').contains(&ch)
                || ('\u{fb00}'..='\u{fb06}').contains(&ch)
        })
}
fn character_geometry(character: &PdfCharacter) -> Option<(f64, f64, f64, f64, f64)> {
    let bounds = character.r#box.as_deref()?;
    let size = character.pdf_style.as_deref()?.font_size?;
    let (x, y, x2, y2) = (bounds.x?, bounds.y?, bounds.x2?, bounds.y2?);
    if [x, y, x2, y2, size].iter().all(|value| value.is_finite())
        && size > 0.0 && x2 > x && y2 > y {
        Some((x, y, x2, y2, size))
    } else {
        None
    }
}
fn reading_lines(characters: &[PdfCharacter]) -> Option<Vec<Vec<usize>>> {
    if characters.is_empty() { return None; }
    let first = &characters[0];
    let first_geometry = character_geometry(first)?;
    let geometries = characters.iter().map(|character| {
        let geometry = character_geometry(character)?;
        if character.vertical.unwrap_or(false)
            || character.formula_layout_id.is_some()
            || character.xobj_id != first.xobj_id
            || character.pdf_style.as_deref()?.font_id.is_none()
            || !matches!(character.scale, None | Some(1.0))
            || (geometry.4 / first_geometry.4 - 1.0).abs() > 0.05
            || !plain_reading_character(character) {
            return None;
        }
        Some(geometry)
    }).collect::<Option<Vec<_>>>()?;
    let mut indexes: Vec<_> = (0..characters.len()).collect();
    indexes.sort_by(|left, right| geometries[*right].1.total_cmp(&geometries[*left].1));
    let mut lines: Vec<Vec<usize>> = Vec::new();
    for index in indexes {
        if let Some(last) = lines.last_mut() {
            let baseline = geometries[last[0]].1;
            if (baseline - geometries[index].1).abs() <= first_geometry.4 * 0.12 {
                last.push(index);
                continue;
            }
            if (baseline - geometries[index].1).abs() < first_geometry.4 * 0.55 {
                return None;
            }
        }
        lines.push(vec![index]);
    }
    for line in &mut lines {
        line.sort_by(|left, right| geometries[*left].0.total_cmp(&geometries[*right].0));
        for pair in line.windows(2) {
            let left = geometries[pair[0]];
            let right = geometries[pair[1]];
            let gap = right.0 - left.2;
            if gap > first_geometry.4 * 1.5
                || gap < -(left.2 - left.0).min(right.2 - right.0) * 0.45 {
                return None;
            }
        }
    }
    for pair in lines.windows(2) {
        let left = geometries[*pair[0].first()?].0.max(geometries[*pair[1].first()?].0);
        let right = pair.iter().map(|line| {
            line.iter().map(|index| geometries[*index].2).fold(f64::NEG_INFINITY, f64::max)
        }).fold(f64::INFINITY, f64::min);
        if right <= left {
            return None;
        }
    }
    Some(lines)
}
fn token_character(character: &PdfCharacter) -> bool {
    character.char_unicode.as_deref().is_some_and(|text| {
        !text.is_empty() && text.chars().all(|ch| {
            ch.is_ascii_alphanumeric() || matches!(ch, '.' | '/' | '-' | '_' | ':' | '?' | '#' | '%' | '&' | '=' | '+' | '~' | '@')
                || ('\u{00c0}'..='\u{024f}').contains(&ch)
                || ('\u{fb00}'..='\u{fb06}').contains(&ch)
        })
    })
}
fn token_neighbors(left: &PdfCharacter, right: &PdfCharacter) -> bool {
    let (Some(a), Some(b)) = (character_geometry(left), character_geometry(right)) else { return false; };
    let (Some(left_style), Some(right_style)) = (left.pdf_style.as_deref(), right.pdf_style.as_deref()) else { return false; };
    let gap = b.0 - a.2;
    token_character(left) && token_character(right)
        && !left.vertical.unwrap_or(false) && !right.vertical.unwrap_or(false)
        && matches!(left.scale, None | Some(1.0)) && matches!(right.scale, None | Some(1.0))
        && left.xobj_id == right.xobj_id
        && left.formula_layout_id.is_none()
        && right.formula_layout_id.is_none()
        && left_style.font_id.is_some() && left_style.font_id == right_style.font_id
        && (a.4 / b.4 - 1.0).abs() <= 0.05
        && (a.1 - b.1).abs() <= a.4 * 0.12
        && gap >= -(a.2 - a.0).min(b.2 - b.0) * 0.45
        && gap <= a.4 * 0.2
}
fn overlapping_layouts(first: i64, second: i64, layouts: &[babeldoc_il_types::PageLayout]) -> bool {
    let bounds = |id| layouts.iter().find(|layout| layout.id == Some(id))
        .and_then(|layout| layout.r#box.as_deref())
        .and_then(|bounds| Some((bounds.x?, bounds.y?, bounds.x2?, bounds.y2?)));
    let (Some(a), Some(b)) = (bounds(first), bounds(second)) else { return false; };
    [a.0, a.1, a.2, a.3, b.0, b.1, b.2, b.3].iter().all(|value| value.is_finite())
        && a.2 > a.0 && b.2 > b.0 && a.3 > a.1 && b.3 > b.1
        && a.2.min(b.2) - a.0.max(b.0) >= (a.2 - a.0).min(b.2 - b.0) * 0.5
        && a.1 <= b.3 && b.1 <= a.3
}
fn reconcile_token_layouts(
    characters: &[PdfCharacter],
    assignments: &mut [Option<Layout>],
    layouts: &[babeldoc_il_types::PageLayout],
) {
    let allowed = |layout: &Option<Layout>| layout.as_ref().is_some_and(|layout| {
        layout.id.is_some() && matches!(layout.name.as_deref(), Some("plain text" | "tiny text" | "text" | "title"))
    });
    let mut start = 0;
    while start < characters.len() {
        let mut end = start + 1;
        while end < characters.len() && allowed(&assignments[end - 1]) && allowed(&assignments[end])
            && token_neighbors(&characters[end - 1], &characters[end]) {
            end += 1;
        }
        if end - start >= 3 {
            let mut counts: HashMap<i64, usize> = HashMap::new();
            for layout in assignments[start..end].iter().flatten() {
                if let Some(id) = layout.id { *counts.entry(id).or_default() += 1; }
            }
            if counts.len() > 1 {
                if let Some((&id, &count)) = counts.iter().max_by_key(|entry| entry.1) {
                    let owner_name = assignments[start..end].iter().flatten()
                        .find(|layout| layout.id == Some(id)).and_then(|layout| layout.name.as_deref());
                    if count * 5 >= (end - start) * 3
                        && counts.keys().all(|other| *other == id || overlapping_layouts(id, *other, layouts))
                        && characters[start..end].iter().zip(&assignments[start..end]).all(|(character, assignment)| {
                            if assignment.as_ref().and_then(|layout| layout.id) == Some(id) {
                                return true;
                            }
                            if assignment.as_ref().and_then(|layout| layout.name.as_deref()) == owner_name {
                                return false;
                            }
                            let owner = layouts.iter().find(|layout| layout.id == Some(id)).and_then(|layout| layout.r#box.as_deref());
                            let visual = character.visual_bbox.as_deref().and_then(|visual| visual.r#box.as_deref());
                            match (owner, visual) {
                                (Some(owner), Some(visual)) => {
                                    lh::calculate_iou_for_boxes(visual, owner).is_ok_and(|overlap| overlap >= 0.5)
                                }
                                _ => false,
                            }
                        }) {
                        let owner = assignments[start..end].iter().flatten().find(|layout| layout.id == Some(id)).cloned();
                        for assignment in &mut assignments[start..end] { *assignment = owner.clone(); }
                    }
                }
            }
        }
        start = end;
    }
}
fn reference_character_offsets(characters: &[C], view: &View<'_>) -> Result<Vec<usize>, StageError> {
    let mut offsets = Vec::with_capacity(characters.len() + 1);
    let mut offset = 0;
    for character in characters {
        offsets.push(offset);
        offset += character.char_unicode(view)?.as_deref().unwrap_or("").len();
    }
    offsets.push(offset);
    Ok(offsets)
}

fn unique_reference_offset(offsets: &[usize], offset: usize) -> Option<usize> {
    let index = offsets.partition_point(|value| *value < offset);
    if offsets.get(index) != Some(&offset)
        || (index > 0 && offsets[index - 1] == offset)
        || offsets.get(index + 1) == Some(&offset) {
        None
    } else {
        Some(index)
    }
}

#[cfg(test)]
mod reference_offset_tests {
    use super::unique_reference_offset;

    #[test]
    fn duplicate_and_missing_offsets_are_not_split_boundaries() {
        assert_eq!(unique_reference_offset(&[0, 2, 5, 8], 5), Some(2));
        assert_eq!(unique_reference_offset(&[0, 2, 2, 5], 2), None);
        assert_eq!(unique_reference_offset(&[0, 2, 5], 3), None);
        assert_eq!(unique_reference_offset(&[0, 2, 5, 5], 5), None);
    }
}

fn reference_start_x(
    characters: &[C],
    offsets: &[usize],
    start: usize,
    view: &View<'_>,
) -> Result<Option<f64>, StageError> {
    let Some(index) = unique_reference_offset(offsets, start) else {
        return Ok(None);
    };
    if index >= characters.len() {
        return Ok(None);
    }
    let current = visual(&characters[index], view)?;
    if index == 0 {
        return Ok(current.x);
    }
    let mut previous_index = index - 1;
    while previous_index > 0 && characters[previous_index].char_unicode(view)?.as_deref().is_some_and(space) {
        previous_index -= 1;
    }
    let previous = visual(&characters[previous_index], view)?;
    let current_y = need(current.y, "reference current y")?;
    let previous_y = need(previous.y, "reference previous y")?;
    let current_height = need(current.y2, "reference current y2")? - current_y;
    let previous_height = need(previous.y2, "reference previous y2")? - previous_y;
    Ok(((current_y - previous_y).abs() >= (current_height.max(previous_height) * 0.4).max(2.0))
        .then_some(current.x).flatten())
}

fn reference_start_position(
    characters: &[C],
    offsets: &[usize],
    start: usize,
    left: f64,
    view: &View<'_>,
) -> Result<bool, StageError> {
    Ok(reference_start_x(characters, offsets, start, view)?
        .is_some_and(|position| (position - left).abs() <= 8.0))
}

fn reference_start_follows_previous_line(characters: &[C], offsets: &[usize], start: usize, view: &View<'_>) -> Result<bool, StageError> {
    let Some(index) = unique_reference_offset(offsets, start) else { return Ok(false) };
    if index == 0 || index >= characters.len() { return Ok(false) }
    let mut prior = index - 1;
    while prior > 0 && characters[prior].char_unicode(view)?.as_deref().is_some_and(space) { prior -= 1; }
    let current = visual(&characters[index], view)?;
    let previous = visual(&characters[prior], view)?;
    let (Some(current_y), Some(current_top), Some(previous_y), Some(previous_top)) =
        (current.y, current.y2, previous.y, previous.y2) else { return Ok(false) };
    if ![current_y, current_top, previous_y, previous_top].iter().all(|value| value.is_finite())
        || current_top <= current_y || previous_top <= previous_y { return Ok(false) }
    Ok(previous_y - current_y >= ((current_top - current_y).max(previous_top - previous_y) * 0.4).max(2.0))
}

fn reference_end_before_following_text(
    text: &str,
    start: usize,
    maximum_end: usize,
    characters: &[C],
    offsets: &[usize],
    view: &View<'_>,
) -> Result<usize, StageError> {
    let entry = &text[start..maximum_end];
    let Some(terminal) = REFERENCE_TERMINAL.find(entry) else { return Ok(maximum_end) };
    let after_start = start + terminal.end();
    let after = &text[after_start..maximum_end];
    let Some(offset) = after.find(|character: char| !character.is_whitespace()) else { return Ok(maximum_end) };
    let next = after_start + offset;
    let lower = after[offset..].to_ascii_lowercase();
    if lower.starts_with("doi:") || lower.starts_with("https://") || lower.starts_with("http://")
        || lower.starts_with("medline") || lower.starts_with("pubmed") {
        let Some(index) = offsets.binary_search(&next).ok() else { return Ok(maximum_end) };
        for following in index + 1..characters.len() {
            let position = offsets[following];
            if position >= maximum_end { break }
            if characters[following].char_unicode(view)?.as_deref().is_some_and(space) { continue }
            if reference_start_x(characters, offsets, position, view)?.is_some() {
                return Ok(position);
            }
        }
        return Ok(maximum_end);
    }
    if reference_start_x(characters, offsets, next, view)?.is_some() {
        Ok(next)
    } else {
        Ok(maximum_end)
    }
}

fn numbered_reference_ranges(
    text: &str,
    characters: &[C],
    offsets: &[usize],
    view: &View<'_>,
) -> Result<Vec<crate::shared::bibliography::ReferenceRange>, StageError> {
    let mut candidates = Vec::new();
    let mut excluded_years = Vec::new();
    for candidate in crate::shared::bibliography::numbered_reference_candidates(text) {
        if candidate.start > 0 && text[..candidate.start].trim_end().ends_with('(') {
            continue;
        }
        if (1800..=2099).contains(&candidate.number) && !text[candidate.start..].starts_with('[') {
            if let Some(position) = reference_start_x(characters, offsets, candidate.start, view)? {
                excluded_years.push((candidate.start, position));
            }
            continue;
        }
        if let Some(position) = reference_start_x(characters, offsets, candidate.start, view)? {
            candidates.push((candidate, position));
        }
    }
    let mut best = Vec::new();
    for (_, anchor) in &candidates {
        let cluster = candidates.iter().filter(|(_, position)| (position - anchor).abs() <= 8.0)
            .map(|(candidate, _)| candidate.clone()).collect::<Vec<_>>();
        let mut start = 0;
        for index in 1..=cluster.len() {
            let separated = if index == cluster.len() { true } else {
                let prev = offsets.binary_search(&cluster[index - 1].start).ok();
                let next = offsets.binary_search(&cluster[index].start).ok();
                match (prev, next) {
                    (Some(prev), Some(next)) => {
                        let previous = visual(&characters[prev], view)?;
                        let current = visual(&characters[next], view)?;
                        (need(previous.y, "reference previous y")? - need(current.y, "reference current y")?).abs() > 150.0
                    }
                    _ => true,
                }
            };
            if separated {
                let run = cluster[start..index].to_vec();
                if run.len() > best.len() { best = run; }
                start = index;
            }
        }
    }
    let mut candidates = best;
    if candidates.len() < 3 || candidates.windows(2).any(|pair| pair[1].number != pair[0].number + 1) {
        return Ok(Vec::new());
    }
    for index in 0..candidates.len() - 1 {
        candidates[index].end = candidates[index + 1].start;
    }
    let final_start = candidates.last().unwrap().start;
    let final_index = offsets.binary_search(&final_start).ok();
    let mut final_end = text.len();
    if let Some(final_index) = final_index {
        let start_y = need(visual(&characters[final_index], view)?.y, "reference start y")?;
        for index in final_index + 1..characters.len() {
            let current = visual(&characters[index], view)?;
            let current_y = need(current.y, "reference end y")?;
            if (start_y - current_y).abs() <= 150.0 { continue }
            let candidate_end = offsets[index];
            if text[final_start..candidate_end].chars().filter(|character| *character == '(').count()
                == text[final_start..candidate_end].chars().filter(|character| *character == ')').count() {
                final_end = candidate_end;
                break;
            }
        }
    }
    candidates.last_mut().unwrap().end = final_end;
    let last = candidates.last_mut().unwrap();
    last.end = reference_end_before_following_text(text, last.start, last.end, characters, offsets, view)?;
    for (start, position) in excluded_years {
        if !candidates.iter().any(|candidate| {
            reference_start_x(characters, offsets, candidate.start, view).ok().flatten()
                .is_some_and(|marker_x| (marker_x - position).abs() <= 8.0)
        }) {
            continue;
        }
        let Some(candidate) = candidates.iter_mut().find(|candidate| candidate.start < start && start < candidate.end) else { continue };
        let prefix = text[candidate.start..start].trim_end();
        let balanced = prefix.chars().filter(|character| *character == '(').count()
            == prefix.chars().filter(|character| *character == ')').count();
        if start - candidate.start > 8 && prefix.ends_with('.') && balanced {
            candidate.end = start;
        }
    }
    let dated = candidates.iter().filter(|candidate| {
        REFERENCE_YEAR.is_match(&text[candidate.start..candidate.end])
    }).count();
    let attributed = candidates.iter().filter(|candidate| {
        REFERENCE_AUTHOR.is_match(&text[candidate.start..candidate.end])
    }).count();
    if dated * 2 < candidates.len() || attributed * 2 < candidates.len() {
        return Ok(Vec::new());
    }
    Ok(candidates)
}

fn adjacent_numbered_reference_ranges(
    text: &str,
    characters: &[C],
    offsets: &[usize],
    contexts: &[ReferenceContext],
    bounds: &B,
    view: &View<'_>,
) -> Result<Vec<crate::shared::bibliography::ReferenceRange>, StageError> {
    let mut result = Vec::new();
    for candidate in crate::shared::bibliography::numbered_reference_candidates(text) {
        if (1800..=2099).contains(&candidate.number) && !text[candidate.start..].starts_with('[') {
            continue;
        }
        if !contexts.iter().any(|context| {
            (context.number.checked_add(1) == Some(candidate.number)
                || candidate.number.checked_add(1) == Some(context.number))
                && candidate_near_reference(bounds, context)
        }) { continue }
        if reference_start_x(characters, offsets, candidate.start, view)?.is_none() {
            continue;
        }
        let entry = &text[candidate.start..];
        if REFERENCE_AUTHOR.is_match(entry) && REFERENCE_YEAR.is_match(entry)
            && (REFERENCE_VOLUME_PAGES.is_match(entry) || entry.to_ascii_lowercase().contains("doi:")) {
            let end = reference_end_before_following_text(text, candidate.start, text.len(), characters, offsets, view)?;
            result.push(crate::shared::bibliography::ReferenceRange {
                number: candidate.number,
                start: candidate.start,
                end,
            });
        }
    }
    if result.len() != 1 {
        return Ok(Vec::new());
    }
    Ok(result)
}

// Wide layouts can have nearby edges even when their left margins are far apart.
// Require a complete citation in the next layout at a similar height. Bottom-to-top
// transitions remain subject to the separate wide-column crop checks.
fn aligned_column_reference_ranges(
    page: &Page,
    previous: &P,
    current: &P,
    text: &str,
    characters: &[C],
    offsets: &[usize],
    bounds: &B,
    view: &View<'_>,
) -> Result<Vec<crate::shared::bibliography::ReferenceRange>, StageError> {
    use crate::shared::bibliography::{ReferenceRange, numbered_reference_candidates};

    if previous.layout_label(view)?.as_deref() != Some("bibliography")
        || current.layout_label(view)?.as_deref() != Some("plain text") {
        return Ok(Vec::new());
    }
    let (Some(from), Some(to)) = (previous.layout_id(view)?, current.layout_id(view)?) else { return Ok(Vec::new()) };
    let Some(prior) = previous.r#box(view)? else { return Ok(Vec::new()) };
    let (Some(px), Some(py), Some(x), Some(y)) = (prior.x(view)?, prior.y2(view)?, bounds.x, bounds.y2)
        else { return Ok(Vec::new()) };
    if from == to || ![px, py, x, y].iter().all(|v| v.is_finite()) || x <= px + 400.0 || (y - py).abs() > 80.0 {
        return Ok(Vec::new());
    }
    let layouts = layouts(page, view)?;
    let right = layouts.iter().find(|layout| layout.id == Some(from)).and_then(|layout| layout.r#box.as_ref()?.x2);
    if !right.is_some_and(|edge| edge > px && (0.0..=400.0).contains(&(x - edge))) {
        return Ok(Vec::new());
    }
    let before = text_chars(&all_chars(previous, view)?, view)?;
    let Some(last) = numbered_reference_candidates(&before).into_iter().next()
        .filter(|m| before[..m.start].trim().is_empty()) else { return Ok(Vec::new()) };
    let mut matches = numbered_reference_candidates(text).into_iter()
        .filter(|m| last.number.checked_add(1) == Some(m.number));
    let Some(mut next) = matches.next() else { return Ok(Vec::new()) };
    if matches.next().is_some()
        || ((1800..=2099).contains(&next.number) && !text[next.start..].starts_with('['))
        || !reference_start_position(characters, offsets, next.start, x, view)? {
        return Ok(Vec::new());
    }
    next.end = reference_end_before_following_text(text, next.start, text.len(), characters, offsets, view)?;
    if !NUMBERED_PUBLICATION.is_match(&text[next.start..next.end]) { return Ok(Vec::new()) }
    let prefix = &text[..next.start];
    if prefix.trim().is_empty() { return Ok(vec![next]) }
    if !reference_start_follows_previous_line(characters, offsets, next.start, view)? { return Ok(Vec::new()) }
    let dated = REFERENCE_YEAR.is_match(&before);
    if (dated && before.trim_end().ends_with(',') && REFERENCE_PAGES_DOI.is_match(prefix))
        || (!dated && REFERENCE_YEAR.is_match(prefix) && REFERENCE_VOLUME_PAGES.is_match(prefix)) {
        return Ok(vec![ReferenceRange { number: last.number, start: 0, end: next.start }, next]);
    }
    Ok(Vec::new())
}

fn split_reference_paragraphs(
    paragraphs: &[P],
    page: &Page,
    view: &mut View<'_>,
    debug_ids: &mut dyn DebugIdSource,
    contexts: &[ReferenceContext],
    author_year_context: &std::collections::BTreeSet<usize>,
) -> Result<Vec<P>, StageError> {
    let mut result = Vec::new();
    for (paragraph_index, paragraph) in paragraphs.iter().enumerate() {
        let characters = all_chars(paragraph, view)?;
        let text = text_chars(&characters, view)?;
        if matches!(paragraph.layout_label(view)?.as_deref(), Some("bibliography") | Some("bibliography_unverified")) {
            result.push(paragraph.clone());
            continue;
        }
        if characters.is_empty() {
            result.push(paragraph.clone());
            continue;
        }
        let offsets = reference_character_offsets(&characters, view)?;
        let bounds = box_read(&need(paragraph.r#box(view)?, "paragraph.box")?, view)?;
        let left = need(bounds.x, "paragraph.x")?;
        let mut unverified_starts = std::collections::BTreeSet::new();
        let mut ranges = numbered_reference_ranges(&text, &characters, &offsets, view)?;
        if ranges.is_empty() && !contexts.is_empty() {
            ranges = adjacent_numbered_reference_ranges(&text, &characters, &offsets, contexts, &bounds, view)?;
            if ranges.is_empty() && paragraph_index > 0 {
                ranges = aligned_column_reference_ranges(
                    page, &paragraphs[paragraph_index - 1], paragraph, &text, &characters, &offsets, &bounds, view,
                )?;
                // A publication-like continuation without an explicit identifier needs review.
                if let [fragment, _] = ranges.as_slice() {
                    if !REFERENCE_PAGES_DOI.is_match(&text[..fragment.end]) {
                        unverified_starts.insert(fragment.start);
                    }
                }
            }
        }
        if ranges.is_empty() && crate::shared::bibliography::starts_author_year_reference(&text) {
            let candidates = crate::shared::bibliography::author_year_candidates(&text);
            let mut starts = Vec::new();
            let mut ambiguous_start = None;
            let mut ambiguous_ranges = std::collections::BTreeSet::new();
            for start in candidates {
                if let Some(previous) = starts.last().copied() {
                    if !REFERENCE_TERMINAL.is_match(&text[previous..start]) {
                        continue;
                    }
                }
                if crate::shared::bibliography::starts_author_year_reference(&text[start..]) {
                    if let Some(ambiguous) = ambiguous_start {
                        if !REFERENCE_TERMINAL.is_match(&text[ambiguous..start]) {
                            continue;
                        }
                        ambiguous_start = None;
                    }
                    if text[..start].trim().is_empty()
                        || reference_start_position(&characters, &offsets, start, left, view)? {
                        starts.push(start);
                    } else if !starts.is_empty() {
                        ambiguous_start = Some(start);
                        if let Some(previous) = starts.last() { ambiguous_ranges.insert(*previous); }
                    }
                }
            }
            let complete = starts.iter().enumerate().map(|(index, start)| {
                    let end = starts.get(index + 1).copied().unwrap_or(text.len());
                    let entry = &text[*start..end];
                    crate::shared::bibliography::starts_author_year_reference(entry)
                        && AUTHOR_YEAR_PUBLICATION.find(entry)
                            .is_some_and(|publication| entry[publication.end()..].trim().is_empty())
                }).collect::<Vec<_>>();
            let structurally_verified = complete.len() >= 2
                && complete.iter().filter(|complete| **complete).count() * 4 >= complete.len() * 3;
            let starts_at_beginning = starts.first().is_some_and(|start| text[..*start].trim().is_empty());
            if structurally_verified && starts_at_beginning
                && (author_year_context.contains(&paragraph_index)
                    || paragraph.layout_label(view)?.as_deref() == Some("reference")) {
                for (index, start) in starts.iter().copied().enumerate() {
                    let range_start = if index == 0 { 0 } else { start };
                    if !complete[index] || ambiguous_ranges.contains(&start) { unverified_starts.insert(range_start); }
                    ranges.push(crate::shared::bibliography::ReferenceRange {
                        number: index + 1,
                        start: range_start,
                        end: starts.get(index + 1).copied().unwrap_or(text.len()),
                    });
                }
            } else if author_year_context.contains(&paragraph_index) && starts_at_beginning {
                for (index, start) in starts.iter().copied().enumerate() {
                    let range_start = if index == 0 { 0 } else { start };
                    unverified_starts.insert(range_start);
                    ranges.push(crate::shared::bibliography::ReferenceRange {
                        number: index + 1,
                        start: range_start,
                        end: starts.get(index + 1).copied().unwrap_or(text.len()),
                    });
                }
            }
        }
        if ranges.is_empty() {
            result.push(paragraph.clone());
            continue;
        }
        let mut character_only = true;
        for composition in paragraph.pdf_paragraph_composition_iter(view)? {
            let composition = composition?;
            if composition.pdf_line(view)?.is_none() && composition.pdf_character(view)?.is_none() {
                character_only = false;
                break;
            }
        }
        if !character_only {
            paragraph.set_layout_label(view, Some("bibliography_unverified".into()))?;
            result.push(paragraph.clone());
            continue;
        }
        let indices = ranges.iter().map(|range| {
            Some((unique_reference_offset(&offsets, range.start)?, unique_reference_offset(&offsets, range.end)?, unverified_starts.contains(&range.start)))
        }).collect::<Option<Vec<_>>>();
        let Some(mut indices) = indices else {
            paragraph.set_layout_label(view, Some("bibliography_unverified".into()))?;
            result.push(paragraph.clone());
            continue;
        };
        let original_label = paragraph.layout_label(view)?.clone();
        let mut segments = Vec::new();
        let mut cursor = 0;
        for (start, end, unverified) in indices.drain(..) {
            if cursor < start {
                segments.push((cursor, start, original_label.clone()));
            }
            segments.push((start, end, Some(if unverified { "bibliography_unverified" } else { "bibliography" }.into())));
            cursor = end;
        }
        if cursor < characters.len() {
            segments.push((cursor, characters.len(), original_label.clone()));
        }
        for (entry_index, (start, end, label)) in segments.into_iter().enumerate() {
            let composition = line(&characters[start..end], view)?;
            let entry = if entry_index == 0 {
                paragraph.set_pdf_paragraph_composition(view, vec![composition])?;
                paragraph.set_layout_label(view, label)?;
                paragraph.clone()
            } else {
                let mut entry = paragraph.copy_shallow(view)?;
                entry.pdf_paragraph_composition = vec![composition];
                entry.layout_label = label;
                entry.debug_id = Some(id(debug_ids)?);
                let index = page.pdf_paragraph_len(view)?;
                page.push_pdf_paragraph(view, entry.into_value())?;
                page.pdf_paragraph_at(view, index)?.retain(view)?
            };
            update(&entry, view, true)?;
            result.push(entry);
        }
    }
    Ok(result)
}

fn protect_adjacent_reference_fragments(page: &Page, paragraphs: &[P], view: &mut View<'_>) -> Result<(), StageError> {
    let mut texts = Vec::with_capacity(paragraphs.len());
    let mut labels = Vec::with_capacity(paragraphs.len());
    let mut markers = Vec::with_capacity(paragraphs.len());
    let mut bounds = Vec::with_capacity(paragraphs.len());
    for paragraph in paragraphs {
        let text = text_chars(&all_chars(paragraph, view)?, view)?;
        let marker = crate::shared::bibliography::numbered_reference_candidates(&text)
            .into_iter().next().filter(|candidate| text[..candidate.start].trim().is_empty())
            .map(|candidate| candidate.number);
        texts.push(text);
        labels.push(paragraph.layout_label(view)?.clone());
        markers.push(marker);
        bounds.push(paragraph.r#box(view)?.map(|value| box_read(&value, view)).transpose()?);
    }
    for index in 0..paragraphs.len() {
        if labels[index].as_deref() != Some("plain text") {
            continue;
        }
        let Some(number) = markers[index] else { continue };
        let adjacent = (0..paragraphs.len()).any(|other| {
            labels[other].as_deref() == Some("bibliography")
                && index.abs_diff(other) <= 4
                && markers[other].is_some_and(|neighbor| {
                    neighbor.checked_add(1) == Some(number) || number.checked_add(1) == Some(neighbor)
                })
        });
        if !adjacent {
            continue;
        }
        let complete = REFERENCE_AUTHOR.is_match(&texts[index]) && REFERENCE_YEAR.is_match(&texts[index])
            && (REFERENCE_VOLUME_PAGES.is_match(&texts[index]) || texts[index].to_ascii_lowercase().contains("doi:"))
            && (0..paragraphs.len()).any(|other| {
                labels[other].as_deref() == Some("bibliography")
                    && markers[other].is_some_and(|neighbor| neighbor.checked_add(1) == Some(number) || number.checked_add(1) == Some(neighbor))
                    && bounds[index].as_ref().zip(bounds[other].as_ref()).is_some_and(|(current, previous)| {
                        candidate_near_reference(current, &ReferenceContext { number, bounds: previous.clone(), previous_page: false, page_edge: false })
                    })
            });
        let heading = number == 1 && (0..index).rev().take(3).any(|prior| {
            labels[prior].as_deref() == Some("title")
                && matches!(texts[prior].trim().to_ascii_lowercase().as_str(), "references" | "bibliography")
        });
        if complete || heading {
            paragraphs[index].set_layout_label(view, Some("bibliography".into()))?;
            labels[index] = Some("bibliography".into());
        }
    }
    for next in 0..paragraphs.len() {
        if labels[next].as_deref() != Some("bibliography") {
            continue;
        }
        let Some(number) = markers[next] else { continue };
        let Some(previous) = (0..next).rev().take(6).find(|index| {
            labels[*index].as_deref() == Some("bibliography")
                && markers[*index].and_then(|value| value.checked_add(1)) == Some(number)
        }) else { continue };
        if next == previous + 1 {
            continue;
        }
        let previous_complete = REFERENCE_YEAR.is_match(&texts[previous]) && texts[previous].trim_end().ends_with('.');
        let Some(next_box) = &bounds[next] else { continue };
        let (Some(next_x), Some(next_top), Some(previous_x)) =
            (next_box.x, next_box.y2, bounds[previous].as_ref().and_then(|bounds| bounds.x)) else { continue };
        if ![next_x, next_top, previous_x].iter().all(|value| value.is_finite()) { continue }
        let fragments = (previous + 1..next).collect::<Vec<_>>();
        let adjacent = bounds[previous].as_ref().is_some_and(|previous_box| {
            candidate_near_reference(next_box, &ReferenceContext {
                number, bounds: previous_box.clone(), previous_page: false, page_edge: false,
            })
        });
        let wide_column = (next_x - previous_x).abs() > 400.0;
        if wide_column && (fragments.len() != 1 || previous_complete
            || !(REFERENCE_YEAR.is_match(&texts[fragments[0]]) && REFERENCE_VOLUME_PAGES.is_match(&texts[fragments[0]]))
            || !wide_column_geometry(page, &paragraphs[previous], &paragraphs[fragments[0]], &paragraphs[next], view)?) { continue }
        if fragments.is_empty() || !fragments.iter().all(|index| {
            if labels[*index].as_deref() != Some("plain text") { return false }
            if previous_complete && !is_reference_identifier_fragment(&texts[*index]) { return false }
            if !is_reference_identifier_fragment(&texts[*index])
                && !(REFERENCE_YEAR.is_match(&texts[*index]) && REFERENCE_VOLUME_PAGES.is_match(&texts[*index]))
                && !(adjacent && REFERENCE_YEAR.is_match(&texts[previous])
                    && texts[previous].trim_end().ends_with(',')
                    && REFERENCE_PAGES_DOI.is_match(&texts[*index])) { return false }
            let Some(fragment_box) = &bounds[*index] else { return false };
            let (Some(x), Some(y), Some(top)) = (fragment_box.x, fragment_box.y, fragment_box.y2) else { return false };
            [x, y, top].iter().all(|value| value.is_finite())
                && (next_x - 8.0..=next_x + 50.0).contains(&x)
                && y >= next_top - 3.0 && top <= next_top + 120.0
        }) {
            continue;
        }
        for index in fragments {
            let unverified = wide_column || !is_reference_identifier_fragment(&texts[index]);
            let label = if unverified { "bibliography_unverified" } else { "bibliography" };
            paragraphs[index].set_layout_label(view, Some(label.into()))?;
            labels[index] = Some(label.into());
            if unverified {
                paragraphs[previous].set_layout_label(view, Some("bibliography_unverified".into()))?;
                labels[previous] = Some("bibliography_unverified".into());
            }
        }
    }
    Ok(())
}

fn wide_column_geometry(page: &Page, previous: &P, fragment: &P, next: &P, view: &View<'_>) -> Result<bool, StageError> {
    let Some(crop) = page.cropbox(view)? else { return Ok(false) };
    let Some(crop) = crop.r#box(view)? else { return Ok(false) };
    let crop = box_read(&crop, view)?;
    let (Some(left), Some(bottom), Some(right), Some(top)) = (crop.x, crop.y, crop.x2, crop.y2) else { return Ok(false) };
    if ![left, bottom, right, top].iter().all(|value| value.is_finite()) || right <= left || top <= bottom { return Ok(false) }
    if !page_edge_reference(page, previous, view, false, true)?
        || !page_edge_reference(page, fragment, view, true, false)?
        || !page_edge_reference(page, next, view, true, false)? { return Ok(false) }
    let Some(previous_box) = previous.r#box(view)? else { return Ok(false) };
    let Some(fragment_box) = fragment.r#box(view)? else { return Ok(false) };
    let Some(next_box) = next.r#box(view)? else { return Ok(false) };
    let previous_box = box_read(&previous_box, view)?;
    let fragment_box = box_read(&fragment_box, view)?;
    let next_box = box_read(&next_box, view)?;
    let (Some(previous_x), Some(previous_x2), Some(fragment_x), Some(fragment_y), Some(next_x), Some(next_top)) =
        (previous_box.x, previous_box.x2, fragment_box.x, fragment_box.y, next_box.x, next_box.y2) else { return Ok(false) };
    let middle = left + (right - left) / 2.0;
    Ok(previous_x2 <= middle && fragment_x >= middle && fragment_x > previous_x + 400.0
        && (next_x - 8.0..=next_x + 50.0).contains(&fragment_x)
        && (-3.0..=30.0).contains(&(fragment_y - next_top)))
}

fn protect_merged_wide_column_fragments(page: &Page, paragraphs: &[P], view: &mut View<'_>) -> Result<(), StageError> {
    let Some(crop) = page.cropbox(view)? else { return Ok(()) };
    let Some(crop) = crop.r#box(view)? else { return Ok(()) };
    let crop = box_read(&crop, view)?;
    let (Some(left), Some(bottom), Some(right), Some(top)) = (crop.x, crop.y, crop.x2, crop.y2) else { return Ok(()) };
    if ![left, bottom, right, top].iter().all(|value| value.is_finite()) || right <= left || top <= bottom { return Ok(()) }
    let middle = left + (right - left) / 2.0;
    let page_layouts = layouts(page, view)?;
    for pair in paragraphs.windows(2) {
        let (previous, merged) = (&pair[0], &pair[1]);
        if previous.layout_label(view)?.as_deref() != Some("bibliography")
            || merged.layout_label(view)?.as_deref() != Some("plain text")
            || !page_edge_reference(page, previous, view, false, true)?
            || !page_edge_reference(page, merged, view, true, false)? { continue }
        let (Some(previous_id), Some(merged_id)) = (previous.layout_id(view)?, merged.layout_id(view)?) else { continue };
        if previous_id == merged_id { continue }
        let Some(previous_layout) = page_layouts.iter().find(|layout| layout.id == Some(previous_id)) else { continue };
        let Some(merged_layout) = page_layouts.iter().find(|layout| layout.id == Some(merged_id)) else { continue };
        if !lh::is_text_layout(Some(&Layout::new(previous_layout.id, previous_layout.class_name.clone())))
            || !lh::is_text_layout(Some(&Layout::new(merged_layout.id, merged_layout.class_name.clone()))) { continue }
        let Some(previous_layout_box) = previous_layout.r#box.as_deref() else { continue };
        let Some(merged_layout_box) = merged_layout.r#box.as_deref() else { continue };
        let valid_layout = |bounds: &B| match (bounds.x, bounds.y, bounds.x2, bounds.y2) {
            (Some(x), Some(y), Some(x2), Some(y2)) => [x, y, x2, y2].iter().all(|value| value.is_finite())
                && x >= left && y >= bottom && x2 <= right && y2 <= top && x2 > x && y2 > y,
            _ => false,
        };
        if !valid_layout(previous_layout_box) || !valid_layout(merged_layout_box)
            || previous_layout_box.x2.unwrap() > middle || merged_layout_box.x.unwrap() < middle { continue }
        let Some(previous_bounds) = previous.r#box(view)? else { continue };
        let Some(merged_bounds) = merged.r#box(view)? else { continue };
        let previous_bounds = box_read(&previous_bounds, view)?;
        let merged_bounds = box_read(&merged_bounds, view)?;
        let contained = |inner: &B, outer: &B| match (inner.x, inner.y, inner.x2, inner.y2, outer.x, outer.y, outer.x2, outer.y2) {
            (Some(x), Some(y), Some(x2), Some(y2), Some(ox), Some(oy), Some(ox2), Some(oy2)) =>
                x >= ox - 3.0 && y >= oy - 3.0 && x2 <= ox2 + 3.0 && y2 <= oy2 + 3.0,
            _ => false,
        };
        if !contained(&previous_bounds, previous_layout_box) || !contained(&merged_bounds, merged_layout_box) { continue }
        let (Some(previous_x), Some(previous_x2), Some(merged_x)) = (previous_bounds.x, previous_bounds.x2, merged_bounds.x) else { continue };
        if previous_x2 > middle || merged_x < middle || merged_x <= previous_x + 400.0 { continue }
        let previous_text = text_chars(&all_chars(previous, view)?, view)?;
        if REFERENCE_YEAR.is_match(&previous_text) { continue }
        let Some(previous_marker) = crate::shared::bibliography::numbered_reference_candidates(&previous_text).into_iter()
            .next().filter(|marker| previous_text[..marker.start].trim().is_empty()) else { continue };
        let characters = all_chars(merged, view)?;
        let text = text_chars(&characters, view)?;
        let markers = crate::shared::bibliography::numbered_reference_candidates(&text).into_iter()
            .filter(|marker| marker.start > 0 && previous_marker.number.checked_add(1) == Some(marker.number)).collect::<Vec<_>>();
        if markers.len() != 1 { continue }
        let marker = &markers[0];
        let prefix = &text[..marker.start];
        let following = &text[marker.start..];
        if !(REFERENCE_YEAR.is_match(prefix) && REFERENCE_VOLUME_PAGES.is_match(prefix)
            && REFERENCE_AUTHOR.is_match(following) && REFERENCE_YEAR.is_match(following)
            && REFERENCE_VOLUME_PAGES.is_match(following)) { continue }
        let offsets = reference_character_offsets(&characters, view)?;
        if !reference_start_position(&characters, &offsets, marker.start, merged_x, view)?
            || !reference_start_follows_previous_line(&characters, &offsets, marker.start, view)? { continue }
        let Some(index) = unique_reference_offset(&offsets, marker.start) else { continue };
        let mut prior = index - 1;
        while prior > 0 && characters[prior].char_unicode(view)?.as_deref().is_some_and(space) { prior -= 1; }
        let prior_box = visual(&characters[prior], view)?;
        let current_box = visual(&characters[index], view)?;
        let (Some(prior_y), Some(current_top)) = (prior_box.y, current_box.y2) else { continue };
        if !prior_y.is_finite() || !current_top.is_finite() || !(-3.0..=30.0).contains(&(prior_y - current_top)) { continue }
        previous.set_layout_label(view, Some("bibliography_unverified".into()))?;
        merged.set_layout_label(view, Some("bibliography_unverified".into()))?;
    }
    Ok(())
}

fn is_reference_identifier_fragment(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    !lower.chars().any(char::is_whitespace) && (lower.starts_with("doi:") || lower.starts_with("https://doi.org/")
        || lower.starts_with("http://doi.org/") || lower.starts_with("https://dx.doi.org/")
        || lower.starts_with("http://dx.doi.org/"))
}

fn protect_reference_link_labels(page: &Page, paragraphs: &[P], view: &mut View<'_>) -> Result<(), StageError> {
    for pair in paragraphs.windows(2) {
        let (previous, anchor) = (&pair[0], &pair[1]);
        if previous.layout_label(view)?.as_deref() != Some("bibliography")
            || anchor.layout_label(view)?.as_deref() != Some("plain text") { continue }
        let (Some(previous_layout), Some(anchor_layout)) = (previous.layout_id(view)?, anchor.layout_id(view)?) else { continue };
        if previous_layout != anchor_layout || !page_edge_reference(page, previous, view, false, false)?
            || !page_edge_reference(page, anchor, view, false, false)? { continue }
        let text = text_chars(&all_chars(anchor, view)?, view)?;
        if !matches!(text.trim(), "Medline" | "PubMed") { continue }
        let previous_text = text_chars(&all_chars(previous, view)?, view)?;
        if !REFERENCE_YEAR.is_match(&previous_text) || !REFERENCE_VOLUME_PAGES.is_match(&previous_text) { continue }
        let Some(previous_box) = previous.r#box(view)? else { continue };
        let Some(anchor_box) = anchor.r#box(view)? else { continue };
        let previous_box = box_read(&previous_box, view)?;
        let anchor_box = box_read(&anchor_box, view)?;
        let (Some(x), Some(y), Some(x2), Some(previous_x), Some(previous_y), Some(previous_x2)) =
            (anchor_box.x, anchor_box.y2, anchor_box.x2, previous_box.x, previous_box.y, previous_box.x2) else { continue };
        if ![x, y, x2, previous_x, previous_y, previous_x2].iter().all(|value| value.is_finite())
            || x < previous_x - 3.0 || x2 > previous_x2 + 3.0
            || !(-3.0..=8.0).contains(&(previous_y - y)) { continue }
        anchor.set_layout_label(view, Some("bibliography_unverified".into()))?;
    }
    Ok(())
}

#[cfg(feature = "reference-test-hooks")]
#[doc(hidden)]
pub fn test_reference_link_labels(document: &mut ir::Document) -> Result<(), StageError> {
    let mut view = document.view::<ParagraphFinderView>();
    let page = view.document().page_at(&view, 0)?;
    let paragraphs = page.pdf_paragraph_iter(&view)?.collect::<Result<Vec<_>, _>>()?;
    protect_reference_link_labels(&page, &paragraphs, &mut view)
}

fn protect_previous_page_fragments(
    page: &Page,
    paragraphs: &[P],
    previous: &[ReferenceContext],
    view: &mut View<'_>,
) -> Result<(), StageError> {
    for (index, paragraph) in paragraphs.iter().enumerate() {
        if paragraph.layout_label(view)?.as_deref() != Some("bibliography") { continue }
        let text = text_chars(&all_chars(paragraph, view)?, view)?;
        let Some(marker) = crate::shared::bibliography::numbered_reference_candidates(&text)
            .into_iter().next().filter(|candidate| text[..candidate.start].trim().is_empty()) else { continue };
        let Some(context) = previous.last().filter(|context| {
            context.page_edge && context.number.checked_add(1) == Some(marker.number)
        }) else { continue };
        let Some(next_box) = paragraph.r#box(view)?.map(|bounds| box_read(&bounds, view)).transpose()? else { continue };
        if !candidate_near_reference(&next_box, context) { continue }
        for fragment in paragraphs[..index].iter().rev().take(3) {
            if fragment.layout_label(view)?.as_deref() != Some("plain text") { break }
            if !page_edge_reference(page, fragment, view, true, false)? { break }
            let Some(bounds) = fragment.r#box(view)?.map(|bounds| box_read(&bounds, view)).transpose()? else { break };
            let (Some(x), Some(y), Some(top), Some(next_x), Some(next_top)) =
                (bounds.x, bounds.y, bounds.y2, next_box.x, next_box.y2) else { break };
            let fragment_text = text_chars(&all_chars(fragment, view)?, view)?;
            if !(next_x - 8.0..=next_x + 50.0).contains(&x)
                || y < next_top - 3.0 || top > next_top + 120.0
                || !is_reference_identifier_fragment(&fragment_text) { break }
            fragment.set_layout_label(view, Some("bibliography_unverified".into()))?;
        }
    }
    Ok(())
}

fn split_lines(p: &P, v: &mut View<'_>) -> Result<bool, StageError> {
    let mut cs = vec![];
    let mut others = vec![];
    for child_index in 0..p.pdf_paragraph_composition_len(v)? {
        let c = p.pdf_paragraph_composition_at(v, child_index)?;
        if let Some(ch) = c.pdf_character(v)? {
            cs.push(ch.retain(v)?);
        } else {
            others.push(c.retain(v)?);
        }
    }
    if cs.is_empty() {
        return Ok(false);
    }
    if others.is_empty() && !matches!(p.layout_label(v)?.as_deref(),
        Some("table_text" | "table_cell" | "table_cell_hybrid" | "wired_table_cell" | "wireless_table_cell")) {
        let snapshots = cs.iter().map(|ch| character(ch, v)).collect::<Result<Vec<_>, _>>()?;
        if let Some(lines) = reading_lines(&snapshots) {
            let mut out = Vec::with_capacity(lines.len());
            for indices in lines {
                let selected = indices.into_iter().map(|index| cs[index].clone()).collect::<Vec<_>>();
                out.push(line(&selected, v)?);
            }
            p.set_pdf_paragraph_composition(v, out)?;
            update(p, v, false)?;
            return Ok(true);
        }
    }
    let bounds = cs
        .iter()
        .map(|c| {
            let b = visual(c, v)?;
            Ok((need(b.y, "y")?, need(b.y2, "y2")?))
        })
        .collect::<Result<Vec<_>, StageError>>()?;
    let min = bounds.iter().map(|b| b.0).fold(f64::INFINITY, f64::min);
    let max = bounds.iter().map(|b| b.1).fold(f64::NEG_INFINITY, f64::max);
    let step = 0.25;
    let m = ((max - min) / step).ceil() as usize;
    let mut separators = vec![];
    if max - min >= 5. && m > 0 {
        let mut hist = vec![0i32; m + 1];
        for (lo, hi) in &bounds {
            let start = ((max as f32 - *hi as f32) / step as f32).floor() as i32;
            let end =
                (((max as f32 - *lo as f32) / step as f32).floor() as i32 + 1).clamp(0, m as i32);
            for (i, delta) in [(start, 1i32), (end, -1i32)] {
                let i = if i < 0 { i + (m + 1) as i32 } else { i };
                if i >= 0 && (i as usize) <= m {
                    hist[i as usize] = hist[i as usize].wrapping_add(delta);
                }
            }
        }
        let mut sum = 0i32;
        let mut gap = None;
        for (i, h) in hist[..m].iter().enumerate() {
            sum = sum.wrapping_add(*h);
            if sum < 1 && gap.is_none() {
                gap = Some(i);
            } else if sum >= 1 {
                if let Some(start) = gap.take() {
                    separators.push(max - start as f64 * step);
                }
            }
        }
        if let Some(start) = gap {
            separators.push(max - start as f64 * step);
        }
        separators.sort_by(|a, b| b.total_cmp(a));
    }
    let mut lists = vec![vec![]; separators.len() + 1];
    for (ch, b) in cs.into_iter().zip(bounds) {
        let center = (b.0 + b.1) / 2.;
        let mut slot = 0;
        for sep in &separators {
            if center > *sep {
                break;
            }
            slot += 1;
        }
        lists[slot].push(ch);
    }
    let mut out = vec![];
    for cs in lists {
        if !cs.is_empty() {
            out.push(line(&cs, v)?);
        }
    }
    for c in others {
        out.push(c.share(v)?);
    }
    p.set_pdf_paragraph_composition(v, out)?;
    update(p, v, false)?;
    Ok(false)
}
fn dummy(
    source: &C,
    b: B,
    v: &mut View<'_>,
) -> Result<ir::FieldValue<types::PdfCharacter>, StageError> {
    let style = source.pdf_style(v)?.map(|s| s.share(v)).transpose()?;
    let shared = box_value(b.clone());
    // Python gives the dummy's PDF and visual boxes the same object.
    Ok(ir::PdfCharacterInit {
        pdf_style: style,
        r#box: Some(shared),
        char_unicode: Some(" ".into()),
        synthetic_spacing: Some(true),
        scale: source.scale(v)?,
        advance: Some(need(b.x2, "x2")? - need(b.x, "x")?),
        visual_bbox: Some(
            ir::VisualBboxInit {
                r#box: Some(box_value(b)),
            }
            .into_value(),
        ),
        ..Default::default()
    }
    .into_value())
}
fn dummy_share_box(ch: &C, v: &mut View<'_>) -> Result<(), StageError> {
    let b = need(ch.r#box(v)?, "dummy.box")?.share(v)?;
    need(ch.visual_bbox(v)?, "dummy.visual")?.set_box(v, Some(b))?;
    Ok(())
}
enum SpaceList {
    Line(Cursor<types::PdfLine>),
    Formula(Cursor<types::PdfFormula>),
    Same(Cursor<types::PdfSameStyleCharacters>),
}
impl SpaceList {
    fn characters(&self, v: &View<'_>) -> Result<Vec<C>, StageError> {
        Ok(match self {
            Self::Line(c) => c.pdf_character_iter(v)?.collect::<Result<Vec<_>, _>>()?,
            Self::Formula(c) => c.pdf_character_iter(v)?.collect::<Result<Vec<_>, _>>()?,
            Self::Same(c) => c.pdf_character_iter(v)?.collect::<Result<Vec<_>, _>>()?,
        })
    }
    fn replace(
        &self,
        v: &mut View<'_>,
        values: Vec<ir::FieldValue<types::PdfCharacter>>,
    ) -> Result<(), StageError> {
        match self {
            Self::Line(c) => c.set_pdf_character(v, values)?,
            Self::Formula(c) => c.set_pdf_character(v, values)?,
            Self::Same(c) => c.set_pdf_character(v, values)?,
        };
        Ok(())
    }
    fn push(
        &self,
        v: &mut View<'_>,
        value: ir::FieldValue<types::PdfCharacter>,
    ) -> Result<(), StageError> {
        match self {
            Self::Line(c) => c.push_pdf_character(v, value)?,
            Self::Formula(c) => c.push_pdf_character(v, value)?,
            Self::Same(c) => c.push_pdf_character(v, value)?,
        };
        Ok(())
    }
}
fn space_list(c: &Co, v: &View<'_>) -> Result<Option<SpaceList>, StageError> {
    Ok(if let Some(l) = c.pdf_line(v)? {
        Some(SpaceList::Line(l))
    } else if let Some(s) = c.pdf_same_style_characters(v)? {
        Some(SpaceList::Same(s))
    } else {
        c.pdf_formula(v)?.map(SpaceList::Formula)
    })
}
#[cfg(test)]
fn add_spaces(p: &P, v: &mut View<'_>) -> Result<(), StageError> {
    add_spaces_with_trusted_lines(p, v, false)
}
fn add_spaces_with_trusted_lines(p: &P, v: &mut View<'_>, trusted_lines: bool) -> Result<(), StageError> {
    for child_index in 0..p.pdf_paragraph_composition_len(v)? {
        let c = p.pdf_paragraph_composition_at(v, child_index)?;
        let Some(l) = space_list(&c, v)? else {
            continue;
        };
        let cs = l
            .characters(v)?
            .iter()
            .map(|c| c.retain(v))
            .collect::<Result<Vec<_>, _>>()?;
        let mut distances = vec![];
        for pair in cs.windows(2) {
            let a = box_read(&need(pair[0].r#box(v)?, "box")?, v)?;
            let b = box_read(&need(pair[1].r#box(v)?, "box")?, v)?;
            let d = need(b.x, "x")? - need(a.x2, "x2")?;
            if d > 1. {
                distances.push(d);
            }
        }
        distances.sort_by(f64::total_cmp);
        distances.dedup_by(|a, b| a == b);
        let med = match distances.as_slice() {
            [] => 1.,
            [one] => *one,
            many => many[1],
        };
        let mut out = vec![];
        let mut dummy_indices = vec![];
        for (i, ch) in cs.iter().enumerate() {
            out.push(ch.share(v)?);
            if let Some(next) = cs.get(i + 1) {
                let a = character(ch, v)?;
                let b = character(next, v)?;
                let bb = a.r#box.as_deref().unwrap();
                let d = need(b.r#box.as_deref().unwrap().x, "x")? - need(bb.x2, "x2")?;
                let newline = Layout::is_newline(Some(&a), &b);
                if d >= med || newline {
                    let x = need(bb.x2, "x2")?;
                    dummy_indices.push(out.len());
                    out.push(dummy(
                        ch,
                        B {
                            x: Some(x),
                            y: bb.y,
                            x2: Some(if newline { x } else { x + d.min(med) }),
                            y2: bb.y2,
                        },
                        v,
                    )?);
                }
            }
        }
        l.replace(v, out)?;
        for i in dummy_indices {
            dummy_share_box(&l.characters(v)?[i], v)?;
        }
    }
    let composition_len = p.pdf_paragraph_composition_len(v)?;
    for child_index in 0..composition_len.saturating_sub(1) {
        let first_composition = p.pdf_paragraph_composition_at(v, child_index)?;
        let second_composition = p.pdf_paragraph_composition_at(v, child_index + 1)?;
        let first = chars(&first_composition, v)?;
        let second = chars(&second_composition, v)?;
        let (Some(last), Some(next)) = (first.last(), second.first()) else {
            continue;
        };
        let a = box_read(&need(last.r#box(v)?, "box")?, v)?;
        let b = box_read(&need(next.r#box(v)?, "box")?, v)?;
        let d = need(b.x, "x")? - need(a.x2, "x2")?;
        let left = character(last, v)?;
        let right = character(next, v)?;
        let separated_line = trusted_lines && match (character_geometry(&left), character_geometry(&right)) {
            (Some(first), Some(second)) => {
                (first.1 - second.1).abs() >= first.4.min(second.4) * 0.55
                    && !space(left.char_unicode.as_deref().unwrap_or_default())
                    && !space(right.char_unicode.as_deref().unwrap_or_default())
            }
            _ => false,
        };
        if d > 1. || separated_line {
            if let Some(l) = space_list(&first_composition, v)? {
                let x = need(a.x2, "x2")?;
                let index = l.characters(v)?.len();
                let value = dummy(
                    last,
                    B {
                        x: Some(x),
                        y: a.y,
                        x2: Some(if separated_line { x } else { x + d }),
                        y2: a.y2,
                    },
                    v,
                )?;
                l.push(v, value)?;
                dummy_share_box(&l.characters(v)?[index], v)?;
            }
        }
    }
    Ok(())
}
fn spacing(p: &P, v: &mut View<'_>) -> Result<(), StageError> {
    let mut out = vec![];
    let composition_len = p.pdf_paragraph_composition_len(v)?;
    let mut following_text = vec![false; composition_len];
    let mut has_following_text = false;
    for child_index in (0..composition_len).rev() {
        following_text[child_index] = has_following_text;
        let composition = p.pdf_paragraph_composition_at(v, child_index)?;
        has_following_text |= text_chars(&chars(&composition, v)?, v)?.chars()
            .any(|character| !python_space(character));
    }
    for child_index in 0..composition_len {
        let c = p.pdf_paragraph_composition_at(v, child_index)?;
        if let Some(l) = c.pdf_line(v)? {
            let cs = l.pdf_character_iter(v)?.collect::<Result<Vec<_>, _>>()?;
            let text = text_chars(&cs, v)?;
            if text.trim_matches(python_space).is_empty() {
                continue;
            }
            let mut kept = vec![];
            for ch in cs {
                if !space(ch.char_unicode(v)?.as_deref().unwrap_or("")) || !kept.is_empty() {
                    kept.push(ch.retain(v)?);
                }
            }
            while let Some(c) = kept.last() {
                if !space(c.char_unicode(v)?.as_deref().unwrap_or("")) {
                    break;
                }
                if child_index + 1 < composition_len
                {
                    let source_separator = c.synthetic_spacing(v)? != Some(true)
                        && c.pdf_character_id(v)?.is_some() && following_text[child_index];
                    let wrapped_separator = c.synthetic_spacing(v)? == Some(true)
                        && c.r#box(v)?.is_some_and(|bounds| bounds.x(v).ok() == bounds.x2(v).ok());
                    if source_separator || wrapped_separator {
                        break;
                    }
                }
                kept.pop();
            }
            if !kept.is_empty() {
                out.push(line(&kept, v)?);
            }
        } else {
            out.push(c.share(v)?);
        }
    }
    p.set_pdf_paragraph_composition(v, out)?;
    update(p, v, false)
}
struct Palette {
    colors: HashMap<usize, Cursor<types::GraphicState>>,
}
#[derive(Clone)]
struct ReferenceContext {
    number: usize,
    bounds: B,
    previous_page: bool,
    page_edge: bool,
}

fn candidate_near_reference(
    candidate: &B,
    reference: &ReferenceContext,
) -> bool {
    let (Some(x), Some(top), Some(previous_x), Some(previous_bottom), Some(previous_top)) =
        (candidate.x, candidate.y2, reference.bounds.x, reference.bounds.y, reference.bounds.y2)
    else { return false };
    let same_column = (x - previous_x).abs() <= 50.0;
    let vertical_gap = previous_bottom - top;
    if !reference.previous_page && same_column {
        return (-3.0..=80.0).contains(&vertical_gap);
    }
    let across_column = !reference.previous_page && x > previous_x + 50.0 && x <= previous_x + 400.0;
    let next_page = reference.previous_page && (x - previous_x).abs() <= 400.0;
    (next_page || across_column) && top >= 0.70 * previous_top
}

fn page_edge_reference(page: &Page, paragraph: &P, view: &View<'_>, top: bool, bottom: bool) -> Result<bool, StageError> {
    let Some(crop) = page.cropbox(view)? else { return Ok(false) };
    let Some(crop) = crop.r#box(view)? else { return Ok(false) };
    let Some(bounds) = paragraph.r#box(view)? else { return Ok(false) };
    let crop = box_read(&crop, view)?;
    let bounds = box_read(&bounds, view)?;
    let (Some(cx), Some(cy), Some(cx2), Some(cy2), Some(x), Some(y), Some(x2), Some(y2)) =
        (crop.x, crop.y, crop.x2, crop.y2, bounds.x, bounds.y, bounds.x2, bounds.y2) else { return Ok(false) };
    if ![cx, cy, cx2, cy2, x, y, x2, y2].iter().all(|value| value.is_finite())
        || cx2 <= cx || cy2 <= cy || x2 <= x || y2 <= y
        || x < cx - 3.0 || x2 > cx2 + 3.0 || y < cy - 3.0 || y2 > cy2 + 3.0 { return Ok(false) }
    let height = cy2 - cy;
    Ok((!top || y2 >= cy + height * 0.7) && (!bottom || y <= cy + height * 0.3))
}

fn valid_page_crop(page: &Page, view: &View<'_>) -> Result<bool, StageError> {
    let Some(crop) = page.cropbox(view)? else { return Ok(false) };
    let Some(bounds) = crop.r#box(view)? else { return Ok(false) };
    let bounds = box_read(&bounds, view)?;
    let (Some(x), Some(y), Some(x2), Some(y2)) = (bounds.x, bounds.y, bounds.x2, bounds.y2) else { return Ok(false) };
    Ok([x, y, x2, y2].iter().all(|value| value.is_finite()) && x2 > x && y2 > y)
}

fn valid_paragraph_box(paragraph: &P, view: &View<'_>) -> Result<bool, StageError> {
    let Some(bounds) = paragraph.r#box(view)? else { return Ok(false) };
    let bounds = box_read(&bounds, view)?;
    let (Some(x), Some(y), Some(x2), Some(y2)) = (bounds.x, bounds.y, bounds.x2, bounds.y2) else { return Ok(false) };
    Ok([x, y, x2, y2].iter().all(|value| value.is_finite()) && x2 > x && y2 > y)
}

fn split_reviewed_fragment(
    page: &Page,
    paragraph: &P,
    split: usize,
    next_label: &str,
    view: &mut View<'_>,
    debug_ids: &mut dyn DebugIdSource,
) -> Result<(), StageError> {
    let mut boundary = 0;
    let mut split_composition = None;
    for index in 0..paragraph.pdf_paragraph_composition_len(view)? {
        let composition = paragraph.pdf_paragraph_composition_at(view, index)?;
        boundary += chars(&composition, view)?.len();
        if boundary == split {
            split_composition = Some(index + 1);
            break;
        }
        if boundary > split { break }
    }
    let Some(split_composition) = split_composition else { return Ok(()) };
    if split_composition >= paragraph.pdf_paragraph_composition_len(view)? { return Ok(()) }
    let mut prefix = Vec::new();
    let mut suffix = Vec::new();
    for index in 0..paragraph.pdf_paragraph_composition_len(view)? {
        let composition = paragraph.pdf_paragraph_composition_at(view, index)?.share(view)?;
        if index < split_composition { prefix.push(composition); } else { suffix.push(composition); }
    }
    let mut next = paragraph.copy_shallow(view)?;
    next.pdf_paragraph_composition = suffix;
    next.layout_label = Some(next_label.into());
    next.debug_id = Some(id(debug_ids)?);
    paragraph.set_pdf_paragraph_composition(view, prefix)?;
    update(paragraph, view, true)?;
    let next_index = page.pdf_paragraph_len(view)?;
    page.push_pdf_paragraph(view, next.into_value())?;
    update(&page.pdf_paragraph_at(view, next_index)?, view, true)?;
    Ok(())
}

#[cfg(feature = "reference-test-hooks")]
#[doc(hidden)]
pub fn test_cross_page_fragments(document: &mut ir::Document, total: usize, debug_ids: &mut dyn DebugIdSource) -> Result<(), StageError> {
    protect_cross_page_reference_fragments(&mut document.view::<ParagraphFinderView>(), total, debug_ids)
}

fn protect_cross_page_reference_fragments(view: &mut View<'_>, total: usize, debug_ids: &mut dyn DebugIdSource) -> Result<(), StageError> {
    for page_index in 0..total.saturating_sub(1) {
        let page = view.document().page_at(view, page_index)?;
        let next_page = view.document().page_at(view, page_index + 1)?;
        let count = page.pdf_paragraph_len(view)?;
        if count == 0 || next_page.pdf_paragraph_len(view)? == 0 { continue }
        let previous = page.pdf_paragraph_at(view, count - 1)?;
        let mut first_content = None;
        for index in 0..next_page.pdf_paragraph_len(view)? {
            let candidate = next_page.pdf_paragraph_at(view, index)?;
            let mut debug_only = candidate.pdf_paragraph_composition_len(view)? > 0;
            for composition in candidate.pdf_paragraph_composition_iter(view)? {
                let composition = composition?;
                let debug = match composition.pdf_same_style_unicode_characters(view)? {
                    Some(characters) => characters.debug_info(view)? == Some(true),
                    None => false,
                };
                if !debug {
                    debug_only = false;
                    break;
                }
            }
            if !debug_only { first_content = Some(index); break }
        }
        let Some(mut first_content) = first_content else { continue };
        let candidate = next_page.pdf_paragraph_at(view, first_content)?;
        if matches!(candidate.layout_label(view)?.as_deref(), Some("header" | "page_header" | "page_header_hybrid")) {
            let Some(crop) = next_page.cropbox(view)? else { continue };
            let Some(crop) = crop.r#box(view)? else { continue };
            let crop = box_read(&crop, view)?;
            let Some(bounds) = candidate.r#box(view)? else { continue };
            let bounds = box_read(&bounds, view)?;
            let (Some(cx), Some(cy), Some(cx2), Some(cy2), Some(x), Some(y), Some(x2), Some(y2)) =
                (crop.x, crop.y, crop.x2, crop.y2, bounds.x, bounds.y, bounds.x2, bounds.y2) else { continue };
            if ![cx, cy, cx2, cy2, x, y, x2, y2].iter().all(|value| value.is_finite())
                || cx2 <= cx || cy2 <= cy || x2 <= x || y2 <= y
                || x < cx || x2 > cx2 || y < cy + (cy2 - cy) * 0.9 || y2 > cy2
                || y2 - y > (cy2 - cy) * 0.05 { continue }
            let Some(layout_id) = candidate.layout_id(view)? else { continue };
            let page_layouts = layouts(&next_page, view)?;
            let Some(layout) = page_layouts.iter().find(|layout| layout.id == Some(layout_id)) else { continue };
            if layout.class_name.as_deref() != candidate.layout_label(view)?.as_deref() { continue }
            let Some(layout_box) = layout.r#box.as_deref() else { continue };
            let (Some(lx), Some(ly), Some(lx2), Some(ly2)) = (layout_box.x, layout_box.y, layout_box.x2, layout_box.y2) else { continue };
            if ![lx, ly, lx2, ly2].iter().all(|value| value.is_finite())
                || lx < cx || ly < cy || lx2 > cx2 || ly2 > cy2 || lx2 <= lx || ly2 <= ly
                || x < lx - 3.0 || y < ly - 3.0 || x2 > lx2 + 3.0 || y2 > ly2 + 3.0 { continue }
            first_content += 1;
            if first_content >= next_page.pdf_paragraph_len(view)? { continue }
            let next = next_page.pdf_paragraph_at(view, first_content)?;
            let Some(next_bounds) = next.r#box(view)? else { continue };
            let next_bounds = box_read(&next_bounds, view)?;
            if !next_bounds.y2.is_some_and(|next_top| next_top.is_finite() && next_top <= y - 3.0) { continue }
        }
        let fragment = next_page.pdf_paragraph_at(view, first_content)?;
        let previous_crop_valid = valid_page_crop(&page, view)?;
        let next_crop_valid = valid_page_crop(&next_page, view)?;
        let valid_crops = previous_crop_valid && next_crop_valid;
        if (previous_crop_valid && !page_edge_reference(&page, &previous, view, false, true)?)
            || (next_crop_valid && !page_edge_reference(&next_page, &fragment, view, true, false)?) { continue }
        if !valid_paragraph_box(&previous, view)? || !valid_paragraph_box(&fragment, view)? { continue }
        let previous_text = text_chars(&all_chars(&previous, view)?, view)?;
        let fragment_text = text_chars(&all_chars(&fragment, view)?, view)?;
        if !valid_crops && previous.layout_label(view)?.as_deref() == Some("bibliography")
            && fragment.layout_label(view)?.as_deref() == Some("plain text")
            && !REFERENCE_YEAR.is_match(&previous_text) {
            let markers = crate::shared::bibliography::numbered_reference_candidates(&previous_text);
            if let Some(previous_marker) = markers.into_iter().next().filter(|marker| previous_text[..marker.start].trim().is_empty()) {
                if let Some(next_marker) = crate::shared::bibliography::numbered_reference_candidates(&fragment_text)
                    .into_iter().find(|marker| marker.start > 0 && previous_marker.number.checked_add(1) == Some(marker.number)) {
                    let prefix = &fragment_text[..next_marker.start];
                    let following = &fragment_text[next_marker.start..];
                    let characters = all_chars(&fragment, view)?;
                    let offsets = reference_character_offsets(&characters, view)?;
                    let next_x = reference_start_x(&characters, &offsets, next_marker.start, view)?;
                    let previous_box = previous.r#box(view)?.map(|bounds| box_read(&bounds, view)).transpose()?;
                    let fragment_box = fragment.r#box(view)?.map(|bounds| box_read(&bounds, view)).transpose()?;
                    let aligned = previous_box.zip(fragment_box).and_then(|(previous, fragment)| previous.x.zip(fragment.x))
                        .zip(next_x).is_some_and(|((previous_x, fragment_x), next_x)|
                            [previous_x, fragment_x, next_x].iter().all(|value| value.is_finite())
                            && (previous_x - fragment_x).abs() <= 50.0 && (next_x - fragment_x).abs() <= 8.0);
                    if aligned && reference_start_follows_previous_line(&characters, &offsets, next_marker.start, view)?
                        && REFERENCE_YEAR.is_match(prefix) && REFERENCE_VOLUME_PAGES.is_match(prefix)
                        && REFERENCE_AUTHOR.is_match(following) && REFERENCE_YEAR.is_match(following)
                        && REFERENCE_VOLUME_PAGES.is_match(following) {
                        previous.set_layout_label(view, Some("bibliography_unverified".into()))?;
                        fragment.set_layout_label(view, Some("bibliography_unverified".into()))?;
                    }
                }
            }
        }
        if previous.layout_label(view)?.as_deref() == Some("bibliography_unverified")
            && fragment.layout_label(view)?.as_deref() == Some("plain text")
            && crate::shared::bibliography::starts_author_year_reference(&previous_text)
            && !AUTHOR_YEAR_PUBLICATION.is_match(&previous_text) {
            let candidates = crate::shared::bibliography::author_year_candidates(&fragment_text);
            if let Some(start) = candidates.into_iter().find(|start| *start > 0
                && crate::shared::bibliography::starts_author_year_reference(&fragment_text[*start..])) {
                let prefix = &fragment_text[..start];
                let following = &fragment_text[start..];
                let characters = all_chars(&fragment, view)?;
                let offsets = reference_character_offsets(&characters, view)?;
                let aligned = previous.r#box(view)?.map(|bounds| box_read(&bounds, view)).transpose()?
                    .zip(fragment.r#box(view)?.map(|bounds| box_read(&bounds, view)).transpose()?)
                    .is_some_and(|(previous, current)| previous.x.zip(current.x)
                        .is_some_and(|(previous_x, current_x)| previous_x.is_finite() && current_x.is_finite()
                            && (previous_x - current_x).abs() <= 50.0));
                let next_x = reference_start_x(&characters, &offsets, start, view)?;
                let next_aligned = next_x.zip(fragment.r#box(view)?.map(|bounds| box_read(&bounds, view)).transpose()?.and_then(|bounds| bounds.x))
                    .is_some_and(|(next_x, fragment_x)| next_x.is_finite() && (next_x - fragment_x).abs() <= 8.0);
                if aligned && (valid_crops || reference_start_follows_previous_line(&characters, &offsets, start, view)?)
                    && REFERENCE_VOLUME_PAGES.is_match(prefix)
                    && AUTHOR_YEAR_PUBLICATION.is_match(following) && next_aligned {
                    fragment.set_layout_label(view, Some("bibliography_unverified".into()))?;
                    if valid_crops && next_page.pdf_paragraph_len(view)? == first_content + 1 {
                        if let Some(split) = unique_reference_offset(&offsets, start) {
                            let next_label = if AUTHOR_YEAR_PUBLICATION.find(following)
                                .is_some_and(|publication| following[publication.end()..].trim().is_empty()) {
                                "bibliography"
                            } else {
                                "bibliography_unverified"
                            };
                            split_reviewed_fragment(&next_page, &fragment, split, next_label, view, debug_ids)?;
                        }
                    }
                }
            }
        }
        if next_page.pdf_paragraph_len(view)? <= first_content + 1 { continue }
        let following = next_page.pdf_paragraph_at(view, first_content + 1)?;
        if !valid_paragraph_box(&following, view)? { continue }
        if next_crop_valid && !page_edge_reference(&next_page, &following, view, false, false)? { continue }
        let fragment_label = fragment.layout_label(view)?;
        let is_abandon = fragment_label.as_deref() == Some("abandon");
        if previous.layout_label(view)?.as_deref() != Some("bibliography")
            || !(fragment_label.as_deref() == Some("plain text") || (is_abandon && valid_crops))
            || following.layout_label(view)?.as_deref() != Some("bibliography") { continue }
        let following_text = text_chars(&all_chars(&following, view)?, view)?;
        if is_abandon && !(REFERENCE_AUTHOR.is_match(&following_text)
            && REFERENCE_YEAR.is_match(&following_text) && REFERENCE_VOLUME_PAGES.is_match(&following_text)) { continue }
        let marker = |text: &str| crate::shared::bibliography::numbered_reference_candidates(text)
            .into_iter().next().filter(|candidate| text[..candidate.start].trim().is_empty())
            .map(|candidate| candidate.number);
        if marker(&previous_text).and_then(|number| number.checked_add(1)) != marker(&following_text)
            || marker(&previous_text).is_none() || REFERENCE_YEAR.is_match(&previous_text)
            || !REFERENCE_YEAR.is_match(&fragment_text) || !REFERENCE_VOLUME_PAGES.is_match(&fragment_text)
            || !fragment_text.trim_end().ends_with('.') { continue }
        let (Some(previous_box), Some(fragment_box), Some(following_box)) = (
            previous.r#box(view)?.map(|bounds| box_read(&bounds, view)).transpose()?,
            fragment.r#box(view)?.map(|bounds| box_read(&bounds, view)).transpose()?,
            following.r#box(view)?.map(|bounds| box_read(&bounds, view)).transpose()?,
        ) else { continue };
        let (Some(previous_x), Some(fragment_x), Some(fragment_y), Some(following_x), Some(following_top)) =
            (previous_box.x, fragment_box.x, fragment_box.y, following_box.x, following_box.y2) else { continue };
        if ![previous_x, fragment_x, fragment_y, following_x, following_top].iter().all(|value| value.is_finite())
            || (previous_x - fragment_x).abs() > 50.0 || (following_x - fragment_x).abs() > 50.0
            || !(-3.0..=if is_abandon { 30.0 } else { 120.0 }).contains(&(fragment_y - following_top)) { continue }
        previous.set_layout_label(view, Some("bibliography_unverified".into()))?;
        fragment.set_layout_label(view, Some("bibliography_unverified".into()))?;
    }
    for page_index in 0..total.saturating_sub(2) {
        let first_page = view.document().page_at(view, page_index)?;
        let middle_page = view.document().page_at(view, page_index + 1)?;
        let last_page = view.document().page_at(view, page_index + 2)?;
        let first_count = first_page.pdf_paragraph_len(view)?;
        if first_count == 0 || middle_page.pdf_paragraph_len(view)? != 1
            || last_page.pdf_paragraph_len(view)? != 1 { continue }
        let first = first_page.pdf_paragraph_at(view, first_count - 1)?;
        let middle = middle_page.pdf_paragraph_at(view, 0)?;
        let last = last_page.pdf_paragraph_at(view, 0)?;
        if !page_edge_reference(&first_page, &first, view, false, true)?
            || !page_edge_reference(&middle_page, &middle, view, true, true)?
            || !page_edge_reference(&last_page, &last, view, true, false)? { continue }
        if first.layout_label(view)?.as_deref() != Some("bibliography")
            || middle.layout_label(view)?.as_deref() != Some("plain text")
            || last.layout_label(view)?.as_deref() != Some("plain text") { continue }
        let first_text = text_chars(&all_chars(&first, view)?, view)?;
        let middle_text = text_chars(&all_chars(&middle, view)?, view)?;
        let last_text = text_chars(&all_chars(&last, view)?, view)?;
        let marker = |text: &str| crate::shared::bibliography::numbered_reference_candidates(text)
            .into_iter().next().filter(|candidate| text[..candidate.start].trim().is_empty())
            .map(|candidate| candidate.number);
        let Some(next_start) = crate::shared::bibliography::numbered_reference_candidates(&last_text)
            .into_iter().find(|candidate| candidate.start > 0
                && marker(&first_text).and_then(|number| number.checked_add(1)) == Some(candidate.number))
            .map(|candidate| candidate.start) else { continue };
        let last_characters = all_chars(&last, view)?;
        let offsets = reference_character_offsets(&last_characters, view)?;
        let Some(next_x) = reference_start_x(&last_characters, &offsets, next_start, view)? else { continue };
        if !next_x.is_finite() { continue }
        let next_text = &last_text[next_start..];
        let last_prefix = &last_text[..next_start];
        if marker(&first_text).is_none() || marker(&first_text).and_then(|number| number.checked_add(1)) != marker(next_text)
            || REFERENCE_YEAR.is_match(&first_text) || REFERENCE_YEAR.is_match(&middle_text)
            || !crate::shared::bibliography::numbered_reference_candidates(&middle_text).is_empty()
            || crate::shared::bibliography::starts_author_year_reference(&middle_text)
            || middle_text.trim_end().ends_with('.') || !REFERENCE_YEAR.is_match(last_prefix)
            || !REFERENCE_VOLUME_PAGES.is_match(last_prefix) || !last_prefix.trim_end().ends_with('.')
            || !REFERENCE_AUTHOR.is_match(next_text) || !REFERENCE_YEAR.is_match(next_text)
            || !REFERENCE_VOLUME_PAGES.is_match(next_text) { continue }
        let mut xs = Vec::new();
        for paragraph in [&first, &middle, &last] {
            if let Some(x) = paragraph.r#box(view)?.map(|bounds| box_read(&bounds, view)).transpose()?.and_then(|bounds| bounds.x) {
                xs.push(x);
            }
        }
        if xs.len() != 3 || xs.iter().any(|x| (x - xs[0]).abs() > 50.0)
            || (next_x - xs[0]).abs() > 8.0 { continue }
        for paragraph in [&first, &middle, &last] {
            paragraph.set_layout_label(view, Some("bibliography_unverified".into()))?;
        }
        if let Some(split) = unique_reference_offset(&offsets, next_start) {
            if split > 0 && split < last_characters.len() {
                let end = reference_end_before_following_text(
                    &last_text, next_start, last_text.len(), &last_characters, &offsets, view,
                )?;
                let next_label = if end == last_text.len()
                    && REFERENCE_TERMINAL.find(next_text)
                        .is_some_and(|terminal| next_text[terminal.end()..].trim().is_empty()) {
                    "bibliography"
                } else {
                    "bibliography_unverified"
                };
                split_reviewed_fragment(&last_page, &last, split, next_label, view, debug_ids)?;
            }
        }
    }
    Ok(())
}
impl Palette {
    fn value(
        &self,
        color: &'static PaletteColor,
        v: &mut View<'_>,
    ) -> Result<ir::FieldValue<types::GraphicState>, StageError> {
        if let Some(c) = self.colors.get(&(color as *const _ as usize)) {
            return Ok(c.share(v)?);
        }
        let state = color.get();
        let Some(babeldoc_il_types::PassthroughValue::Materialized(s)) =
            &state.as_ref().passthrough_per_char_instruction
        else {
            return Err(StageError::failed("palette"));
        };
        Ok(ir::GraphicStateInit {
            passthrough_per_char_instruction: Some(ir::Instructions::Materialized(s.clone())),
            ..Default::default()
        }
        .into_value())
    }
    fn rectangle(
        &mut self,
        page: &Page,
        v: &mut View<'_>,
        b: ir::FieldValue<types::Box>,
        color: &'static PaletteColor,
        fill: bool,
        debug: bool,
        width: Option<f64>,
        xobj: Option<i64>,
    ) -> Result<(), StageError> {
        let state = self.value(color, v)?;
        let i = page.pdf_rectangle_len(v)?;
        page.push_pdf_rectangle(
            v,
            ir::PdfRectangleInit {
                r#box: Some(b),
                graphic_state: Some(state),
                fill_background: Some(fill),
                debug_info: Some(debug),
                line_width: width,
                xobj_id: xobj,
                ..Default::default()
            }
            .into_value(),
        )?;
        let state = need(page.pdf_rectangle_at(v, i)?.graphic_state(v)?, "state")?.retain(v)?;
        self.colors
            .entry(color as *const _ as usize)
            .or_insert(state);
        Ok(())
    }
}
pub fn process_with(
    inputs: &mut ParagraphFinderInputs<'_>,
    document: &mut ir::Document,
    context: &mut StageContext<'_>,
) -> Result<(), StageError> {
    let mut v = document.view::<ParagraphFinderView>();
    let total = v.document().page_len(&v)? as u64;
    let mut palette = Palette {
        colors: HashMap::new(),
    };
    let mut previous_references = Vec::new();
    let mut author_year_section = false;
    for page_index in 0..total as usize {
        let page = v.document().page_at(&v, page_index)?;
        context.check_cancelled()?;
        process_page(&page, &mut v, inputs, &mut palette, &previous_references, &mut author_year_section)?;
        previous_references.clear();
        for paragraph in page.pdf_paragraph_iter(&v)? {
            let paragraph = paragraph?;
            if paragraph.layout_label(&v)?.as_deref() != Some("bibliography") { continue }
            let text = text_chars(&all_chars(&paragraph, &v)?, &v)?;
            let marker = crate::shared::bibliography::numbered_reference_candidates(&text)
                .into_iter().next().filter(|candidate| text[..candidate.start].trim().is_empty());
            if let (Some(marker), Some(bounds)) = (marker, paragraph.r#box(&v)?) {
                previous_references.push(ReferenceContext {
                    number: marker.number, bounds: box_read(&bounds, &v)?, previous_page: true,
                    page_edge: page_edge_reference(&page, &paragraph, &v, false, true)?,
                });
            }
        }
        context.report_progress(1, Some(total))?;
    }
    protect_cross_page_reference_fragments(&mut v, total as usize, inputs.debug_ids)?;
    if total == 0 {
        return Ok(());
    }
    let mut count = 0;
    let mut cid_count = 0;
    for page_index in 0..total as usize {
        let page = v.document().page_at(&v, page_index)?;
        for p in page.pdf_paragraph_iter(&v)? {
            let p = p?;
            count += 1;
            let cs = all_chars(&p, &v)?;
            let mut n = 0;
            for c in &cs {
                if c.char_unicode(&v)?
                    .as_deref()
                    .is_some_and(|s| CID_PATTERN.is_match(s))
                {
                    n += 1;
                }
            }
            if n as f64 > cs.len() as f64 * 0.8 {
                cid_count += 1;
            }
        }
    }
    if count == 0 {
        return Err(StageError::ExtractText(
            "The document contains no paragraphs.".into(),
        ));
    }
    if cid_count as f64 / count as f64 > 0.8 {
        return Err(StageError::ExtractText(
            "The document contains too many CID paragraphs.".into(),
        ));
    }
    drop(palette);
    drop(v);
    document.compact();
    Ok(())
}
fn process_page(
    page: &Page,
    v: &mut View<'_>,
    inputs: &mut ParagraphFinderInputs<'_>,
    palette: &mut Palette,
    previous_references: &[ReferenceContext],
    author_year_section: &mut bool,
) -> Result<(), StageError> {
    let original_layouts = layouts(page, v)?;
    let (index, _) = LayoutIndex::build(&original_layouts)?;
    let text_boxes = original_layouts
        .iter()
        .filter(|l| lh::is_text_layout(Some(&Layout::new(l.id, l.class_name.clone()))))
        .filter_map(|l| l.r#box.as_deref())
        .collect::<Vec<_>>();
    for (i, l) in original_layouts.iter().enumerate() {
        if l.class_name.as_deref() == Some("formula") && !text_boxes.is_empty() {
            let mut isolated = true;
            for b in &text_boxes {
                if lh::calculate_iou_for_boxes(need(l.r#box.as_deref(), "layout.box")?, b)? >= 0.5 {
                    isolated = false;
                    break;
                }
            }
            if isolated {
                page.page_layout_at(v, i)?
                    .set_class_name(v, Some("isolate_formula".into()))?;
            }
        }
    }
    // Python layout_map holds the original objects, so relabeling is visible.
    let (_, map) = LayoutIndex::build(&layouts(page, v)?)?;
    let mut areas = page
        .pdf_character_iter(v)?
        .map(|c| {
            let c = c?;
            let b = visual(&c, v)?;
            Ok((need(b.x2, "x2")? - need(b.x, "x")?) * (need(b.y2, "y2")? - need(b.y, "y")?))
        })
        .collect::<Result<Vec<_>, StageError>>()?;
    areas.sort_by(f64::total_cmp);
    let med = median(&areas);
    let mut current = None::<P>;
    let mut current_layout = None::<Layout>;
    let mut skipped = vec![];
    let mut snapshots = Vec::with_capacity(page.pdf_character_len(v)?);
    let mut assignments = Vec::with_capacity(page.pdf_character_len(v)?);
    for child_index in 0..page.pdf_character_len(v)? {
        let ch = page.pdf_character_at(v, child_index)?;
        let mut snapshot = character(&ch, v)?;
        assignments.push(lh::get_character_layout(&snapshot, &index, &map)?);
        let fid = lh::is_character_in_formula_layout(
            &snapshot,
            &babeldoc_il_types::Page::default(),
            &index,
            &map,
        )?;
        ch.set_formula_layout_id(v, fid)?;
        snapshot.formula_layout_id = fid;
        snapshots.push(snapshot);
    }
    reconcile_token_layouts(&snapshots, &mut assignments, &original_layouts);
    for (child_index, (snapshot, layout)) in snapshots.iter().zip(assignments).enumerate() {
        let ch = page.pdf_character_at(v, child_index)?.retain(v)?;
        if !lh::is_text_layout(layout.as_ref())
            || matches!(
                snapshot.char_unicode.as_deref(),
                Some("(cid:122)" | "(cid:123)" | "(cid:124)" | "(cid:125)")
            )
        {
            skipped.push(ch.share(v)?);
            continue;
        }
        let layout = layout.unwrap();
        let b = visual(&ch, v)?;
        let area = (need(b.x2, "x2")? - need(b.x, "x")?) * (need(b.y2, "y2")? - need(b.y, "y")?);
        let mut new = current.is_none();
        if let (Some(p), Some(old)) = (&current, &current_layout) {
            let comps_len = p.pdf_paragraph_composition_len(v)?;
            if !(area < med * 0.05 && comps_len > 0 && layout.id == old.id)
                && !HEIGHT_NOT_USFUL_CHAR_IN_CHAR
                    .iter()
                    .any(|s| *s == snapshot.char_unicode.as_deref())
            {
                let different_xobj = match comps_len.checked_sub(1) {
                    Some(last) => {
                        match p.pdf_paragraph_composition_at(v, last)?.pdf_character(v)? {
                            Some(c) => c.xobj_id(v)? != snapshot.xobj_id,
                            None => false,
                        }
                    }
                    None => false,
                };
                if (layout.id != old.id
                    && !SPACE_REGEX
                        .find(snapshot.char_unicode.as_deref().unwrap_or(""))
                        .is_some_and(|m| m.start() == 0))
                    || different_xobj
                    || (lh::is_bullet_point(&snapshot) && comps_len == 0)
                {
                    new = true;
                }
            }
        }
        if new {
            let n = page.pdf_paragraph_len(v)?;
            let debug_id = id(inputs.debug_ids)?;
            page.push_pdf_paragraph(
                v,
                ir::PdfParagraphInit {
                    debug_id: Some(debug_id),
                    layout_id: layout.id,
                    layout_label: layout.name.clone(),
                    ..Default::default()
                }
                .into_value(),
            )?;
            current = Some(page.pdf_paragraph_at(v, n)?.retain(v)?);
            current_layout = Some(layout);
        }
        let value = ch.share(v)?;
        current.as_ref().unwrap().push_pdf_paragraph_composition(
            v,
            ir::PdfParagraphCompositionInit {
                pdf_character: Some(value),
                ..Default::default()
            }
            .into_value(),
        )?;
    }
    page.set_pdf_character(v, skipped)?;
    for child_index in 0..page.pdf_paragraph_len(v)? {
        let p = page.pdf_paragraph_at(v, child_index)?;
        update(&p, v, false)?;
    }
    // Even though line threading does not use these sets, Python collects
    // them here; retain its font decoding errors and None/empty regex semantics.
    for font in page.pdf_font_iter(v)? {
        let font = font?;
        crate::shared::formula_helper::font_with_matcher(
            font.name(v)?.as_deref().unwrap_or(""),
            inputs.config.formula_font_pattern_hits.as_ref(),
            inputs.config.formula_matcher.as_deref(),
        )?;
    }
    for xobject in page.pdf_xobject_iter(v)? {
        let xobject = xobject?;
        for font in xobject.pdf_font_iter(v)? {
            let font = font?;
            crate::shared::formula_helper::font_with_matcher(
                font.name(v)?.as_deref().unwrap_or(""),
                inputs.config.formula_font_pattern_hits.as_ref(),
                inputs.config.formula_matcher.as_deref(),
            )?;
        }
    }
    let mut trusted_lines = Vec::with_capacity(page.pdf_paragraph_len(v)?);
    for child_index in 0..page.pdf_paragraph_len(v)? {
        let p = page.pdf_paragraph_at(v, child_index)?;
        trusted_lines.push(split_lines(&p, v)?);
    }
    for child_index in 0..page.pdf_paragraph_len(v)? {
        let p = page.pdf_paragraph_at(v, child_index)?;
        add_spaces_with_trusted_lines(&p, v, trusted_lines[child_index])?;
        spacing(&p, v)?;
        update(&p, v, false)?;
    }
    // Splitting and merging mutate the page paragraph collection, so keep its initial snapshot.
    let initial_paragraphs = page.pdf_paragraph_iter(v)?.collect::<Result<Vec<_>, _>>()?;
    let mut paras = initial_paragraphs
        .iter()
        .map(|p| p.retain(v))
        .collect::<Result<Vec<_>, _>>()?;
    let mut widths = vec![];
    for p in &paras {
        for c in p.pdf_paragraph_composition_iter(v)? {
            let c = c?;
            if let Some(l) = c.pdf_line(v)? {
                let b = box_read(&need(l.r#box(v)?, "line.box")?, v)?;
                widths.push(need(b.x2, "x2")? - need(b.x, "x")?);
            }
        }
    }
    widths.sort_by(f64::total_cmp);
    let width = median(&widths);
    let mut i = 0;
    while i < paras.len() {
        let p = paras[i].clone();
        let composition_len = p.pdf_paragraph_composition_len(v)?;
        for j in 1..composition_len {
            let previous_composition = p.pdf_paragraph_composition_at(v, j - 1)?;
            let current_composition = p.pdf_paragraph_composition_at(v, j)?;
            let Some(prev) = previous_composition.pdf_line(v)? else {
                continue;
            };
            let b = box_read(&need(prev.r#box(v)?, "line.box")?, v)?;
            let text = text_chars_iter(prev.pdf_character_iter(v)?, v)?;
            let bullet = match current_composition.pdf_line(v)? {
                Some(l) if l.pdf_character_len(v)? > 0 => {
                    lh::is_bullet_point(&character(&l.pdf_character_at(v, 0)?, v)?)
                }
                Some(_) => false,
                None => false,
            };
            if DOTS_PATTERN.is_match(&text)
                || (inputs.config.split_short_lines
                    && need(b.x2, "x2")? - need(b.x, "x")?
                        < width * inputs.config.short_line_split_factor)
                || bullet
            {
                let mut tail = Vec::with_capacity(composition_len - j);
                for index in j..composition_len {
                    tail.push(p.pdf_paragraph_composition_at(v, index)?.share(v)?);
                }
                let mut head = Vec::with_capacity(j);
                for index in 0..j {
                    head.push(p.pdf_paragraph_composition_at(v, index)?.share(v)?);
                }
                let label = p.layout_label(v)?.clone();
                let layout_id = p.layout_id(v)?;
                let debug_id = id(inputs.debug_ids)?;
                let n = page.pdf_paragraph_len(v)?;
                page.push_pdf_paragraph(
                    v,
                    ir::PdfParagraphInit {
                        r#box: Some(box_value(B {
                            x: Some(0.),
                            y: Some(0.),
                            x2: Some(0.),
                            y2: Some(0.),
                        })),
                        unicode: Some(String::new()),
                        debug_id: Some(debug_id),
                        layout_label: label,
                        layout_id,
                        pdf_paragraph_composition: tail,
                        ..Default::default()
                    }
                    .into_value(),
                )?;
                let new = page.pdf_paragraph_at(v, n)?.retain(v)?;
                p.set_pdf_paragraph_composition(v, head)?;
                update(&p, v, false)?;
                update(&new, v, false)?;
                paras.insert(i + 1, new);
                break;
            }
        }
        i += 1;
    }
    if inputs.config.merge_alternating_line_numbers.unwrap_or(true) {
        let mut i = 0;
        while i + 2 < paras.len() {
            let mut j = i + 1;
            while j < paras.len() {
                // Python's line-number predicate reads raw line/direct characters;
                // formula and post-translation compositions do not contribute.
                let mut is_line_number = true;
                for composition in paras[j].pdf_paragraph_composition_iter(v)? {
                    let composition = composition?;
                    let mut check_character = |character: C| -> Result<(), StageError> {
                        if !character
                            .char_unicode(v)?
                            .as_deref()
                            .unwrap_or_default()
                            .chars()
                            .all(|c| c.is_ascii_digit() || python_space(c))
                        {
                            is_line_number = false;
                        }
                        Ok(())
                    };
                    if let Some(line) = composition.pdf_line(v)? {
                        for character in line.pdf_character_iter(v)? {
                            check_character(character?)?;
                        }
                    } else if let Some(character) = composition.pdf_character(v)? {
                        check_character(character)?;
                    }
                }
                if is_line_number {
                    j += 1
                } else {
                    break;
                }
            }
            if j > i + 1
                && j < paras.len()
                && paras[i].layout_id(v)?.is_some()
                && paras[i].layout_id(v)? == paras[j].layout_id(v)?
                && paras[i].xobj_id(v)?.is_some()
                && paras[i].xobj_id(v)? == paras[j].xobj_id(v)?
            {
                let tail = paras.remove(j);
                for child_index in 0..tail.pdf_paragraph_composition_len(v)? {
                    let c = tail.pdf_paragraph_composition_at(v, child_index)?;
                    let value = c.share(v)?;
                    paras[i].push_pdf_paragraph_composition(v, value)?;
                }
                update(&paras[i], v, false)?;
            } else {
                i += 1;
            }
        }
    }
    let mut current_author_year_section = *author_year_section;
    let mut author_year_context = std::collections::BTreeSet::new();
    for (paragraph_index, paragraph) in paras.iter().enumerate() {
        if paragraph.layout_label(v)?.as_deref() == Some("title") {
            let title = text_chars(&all_chars(paragraph, v)?, v)?;
            let normalized = title.trim().trim_end_matches(':').to_ascii_lowercase();
            if matches!(normalized.as_str(), "references" | "references and notes" | "bibliography") {
                current_author_year_section = true;
            } else if !normalized.is_empty() && normalized.chars().any(char::is_alphabetic) {
                current_author_year_section = false;
            }
        }
        if current_author_year_section {
            author_year_context.insert(paragraph_index);
        }
    }
    paras = split_reference_paragraphs(&paras, page, v, inputs.debug_ids, &[], &author_year_context)?;
    let mut contexts = previous_references.to_vec();
    for paragraph in &paras {
        if paragraph.layout_label(v)?.as_deref() == Some("bibliography") {
            let text = text_chars(&all_chars(paragraph, v)?, v)?;
            if let Some(candidate) = crate::shared::bibliography::numbered_reference_candidates(&text)
                .into_iter().next().filter(|candidate| text[..candidate.start].trim().is_empty()) {
                if let Some(bounds) = paragraph.r#box(v)? {
                    contexts.push(ReferenceContext {
                        number: candidate.number, bounds: box_read(&bounds, v)?, previous_page: false, page_edge: false,
                    });
                }
            }
        }
    }
    paras = split_reference_paragraphs(&paras, page, v, inputs.debug_ids, &contexts, &Default::default())?;
    protect_adjacent_reference_fragments(page, &paras, v)?;
    protect_reference_link_labels(page, &paras, v)?;
    protect_merged_wide_column_fragments(page, &paras, v)?;
    protect_previous_page_fragments(page, &paras, previous_references, v)?;
    *author_year_section = current_author_year_section;
    let values = paras
        .iter()
        .map(|p| p.share(v))
        .collect::<Result<Vec<_>, _>>()?;
    page.set_pdf_paragraph(v, values)?;
    for p in &paras {
        update(p, v, true)?;
    }
    if inputs.config.ocr_workaround {
        let layouts = layouts(page, v)?;
        for p in &paras {
            let Some(layout_id) = p.layout_id(v)? else {
                continue;
            };
            let layout = layouts
                .iter()
                .find(|l| l.id == Some(layout_id))
                .ok_or_else(|| StageError::failed("layout ID lookup"))?;
            let Some(b) = p.r#box(v)? else { continue };
            let b = box_read(&b, v)?;
            let lb = need(layout.r#box.as_deref(), "layout.box")?;
            let combined = union(&[b, lb.clone()])?;
            let xobj = p.xobj_id(v)?;
            palette.rectangle(
                page,
                v,
                box_value(combined),
                &WHITE,
                true,
                false,
                None,
                xobj,
            )?;
        }
        page.set_pdf_character(v, vec![])?;
    }
    fix_overlap(&paras, page, v)?;
    for p in &paras {
        let mut order = 9_999_999_999_999_999_i64;
        for child_index in 0..p.pdf_paragraph_composition_len(v)? {
            let c = p.pdf_paragraph_composition_at(v, child_index)?;
            if inputs.config.debug {
                if let Some(l) = c.pdf_line(v)? {
                    let b = need(l.r#box(v)?, "line.box")?.share(v)?;
                    palette.rectangle(page, v, b, &INDIGO, false, true, Some(0.2), None)?;
                }
            }
            if c.pdf_line(v)?.is_some()
                || c.pdf_character(v)?.is_some()
                || c.pdf_formula(v)?.is_some()
            {
                for ch in chars(&c, v)? {
                    if let Some(o) = ch.render_order(v)? {
                        order = order.min(o);
                    }
                }
            }
        }
        if order != 9_999_999_999_999_999_i64 {
            p.set_render_order(v, Some(order))?;
        }
    }
    Ok(())
}
fn fix_overlap(paras: &[P], page: &Page, v: &mut View<'_>) -> Result<(), StageError> {
    let n = paras.len();
    if n < 2 {
        return Ok(());
    }
    let limit = n * n;
    let mut iterations = 0;
    while iterations < limit {
        iterations += 1;
        let mut found = false;
        for i in 0..n {
            for j in i + 1..n {
                let (Some(a), Some(b)) = (paras[i].r#box(v)?, paras[j].r#box(v)?) else {
                    continue;
                };
                let aa = box_read(&a, v)?;
                let bb = box_read(&b, v)?;
                if paras[i].xobj_id(v)? != paras[j].xobj_id(v)? {
                    continue;
                }
                let (ax, ay, ax2, ay2) = (
                    need(aa.x, "x")?,
                    need(aa.y, "y")?,
                    need(aa.x2, "x2")?,
                    need(aa.y2, "y2")?,
                );
                let (bx, by, bx2, by2) = (
                    need(bb.x, "x")?,
                    need(bb.y, "y")?,
                    need(bb.x2, "x2")?,
                    need(bb.y2, "y2")?,
                );
                if ax >= bx2
                    || ax2 <= bx
                    || ay >= by2
                    || ay2 <= by
                    || (ay <= by && ay2 >= by2)
                    || (by <= ay && by2 >= ay2)
                {
                    continue;
                }
                let ys = ay.max(by);
                let ye = ay2.min(by2);
                if ye - ys <= 1e-6 || ax2.min(bx2) - ax.max(bx) <= 1e-6 {
                    continue;
                }
                found = true;
                let hi = if ay2 > by && ay < by {
                    j
                } else if ay2 < by2 {
                    j
                } else {
                    i
                };
                let mid = ys + (ye - ys) / 2.;
                let (h, l) = if hi == i { (&a, &b) } else { (&b, &a) };
                if mid > h.y(v)?.unwrap_or(0.) && mid < l.y2(v)?.unwrap_or(0.) {
                    h.set_y(v, Some(mid + 1.))?;
                    l.set_y2(v, Some(mid - 1.))?;
                } else {
                    let higher = paras[hi].debug_id(v)?.as_deref().unwrap_or("None");
                    let lower = paras[if hi == i { j } else { i }]
                        .debug_id(v)?
                        .as_deref()
                        .unwrap_or("None");
                    let hb = box_read(h, v)?;
                    let lb = box_read(l, v)?;
                    warn!(target:LOG_TARGET,"Could not resolve overlap between paragraphs {higher} and {lower} using simple midpoint strategy. Midpoint: {mid}, Higher Box: {hb:?}, Lower Box: {lb:?}");
                }
            }
        }
        if !found {
            break;
        }
    }
    if iterations == limit {
        warn!(target:LOG_TARGET,"Maximum iterations ({iterations}) reached in fix_overlapping_paragraphs for page {}. Some overlaps might remain.",page.page_number(v)?.unwrap_or_default());
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../tests/support/paragraph_spacing_cases.rs"]
mod paragraph_spacing_cases;

#[cfg(test)]
#[path = "../../tests/support/synthetic_spacing_cases.rs"]
mod synthetic_spacing_cases;

#[cfg(test)]
#[path = "../../tests/support/paragraph_reading_cases.rs"]
mod paragraph_reading_cases;
