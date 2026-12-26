use std::sync::LazyLock;

use regex::Regex;

static ENTRY_MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?P<marker>\[(?P<bracket>\d{1,4})\]|(?P<number>\d{1,4})[.)])\s+[A-Z]").unwrap()
});
static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:18|19|20)\d{2}[a-z]?\b").unwrap());
static DOI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b10\.\d{4,9}/\S+").unwrap());
static AUTHOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:[A-Z]\.\s*){1,4}[-\p{L}]").unwrap());
static VOLUME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s+\d+[\s,(]").unwrap());

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceRange {
    pub number: usize,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReferenceParts {
    pub prefix: String,
    pub title: String,
    pub suffix: String,
}

impl ReferenceParts {
    pub fn render(&self, candidate: &str) -> (String, bool) {
        let candidate = candidate.trim();
        let acceptable = !candidate.is_empty()
            && candidate.chars().count() <= self.title.chars().count() * 4 + 128
            && !candidate.chars().any(|character| character.is_control() || matches!(character, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
            && !DOI.is_match(candidate);
        let title = if acceptable { candidate } else { &self.title };
        (format!("{}{title}{}", self.prefix, self.suffix), acceptable)
    }
}

pub fn reference_parts(source: &str, journal_candidates: &[String]) -> Option<ReferenceParts> {
    let marker = ENTRY_MARKER.captures(source)?.name("marker")?;
    if !source[..marker.start()].trim().is_empty() {
        return None;
    }
    let authors = source[marker.end()..].trim_start();
    if authors == "See supplementary materials." {
        return Some(ReferenceParts {
            prefix: source[..source.len() - authors.len()].to_owned(),
            title: authors.to_owned(),
            suffix: String::new(),
        });
    }
    if !AUTHOR.is_match(authors) {
        return None;
    }
    let mut title_start = None;
    for (position, character) in source.char_indices().filter(|(position, _)| *position >= marker.end()) {
        if character != ',' {
            continue;
        }
        let tail = &source[position + 1..];
        let trimmed = tail.trim_start();
        if AUTHOR.is_match(trimmed) {
            continue;
        }
        if trimmed.chars().next().is_some_and(|character| character.is_alphabetic() || matches!(character, '“' | '"')) {
            title_start = Some(position + 1 + tail.len() - trimmed.len());
            break;
        }
    }
    let title_start = title_start?;
    let compact_characters = source.char_indices().filter(|(_, character)| !character.is_whitespace()).collect::<Vec<_>>();
    let compact_source = compact_characters.iter().map(|(_, character)| *character).collect::<String>();
    let journal_start = journal_candidates.iter().filter_map(|journal| {
        let journal = journal.chars().filter(|character| !character.is_whitespace()).collect::<String>();
        if journal.len() < 3 {
            return None;
        }
        compact_source.match_indices(&journal).filter_map(|(compact_start, _)| {
            let start_index = compact_source[..compact_start].chars().count();
            let end_index = start_index + journal.chars().count();
            let start = compact_characters[start_index].0;
            let end = compact_characters[end_index - 1].0 + compact_characters[end_index - 1].1.len_utf8();
            let suffix = &source[end..];
            (start > title_start
                && source[title_start..start].trim_end().ends_with('.')
                && VOLUME.is_match(suffix)
                && YEAR.is_match(suffix))
                .then_some(start)
        }).min()
    }).min()?;
    let title = source[title_start..journal_start].trim_end();
    if title.len() < 8 || title.contains("doi:") {
        return None;
    }
    let title_end = title_start + title.len();
    Some(ReferenceParts {
        prefix: source[..title_start].to_owned(),
        title: title.to_owned(),
        suffix: source[title_end..].to_owned(),
    })
}

pub fn reference_ranges(text: &str) -> Vec<ReferenceRange> {
    let mut entries: Vec<ReferenceRange> = ENTRY_MARKER.captures_iter(text).filter_map(|capture| {
        Some(ReferenceRange {
            number: capture.name("number").or_else(|| capture.name("bracket"))?.as_str().parse().ok()?,
            start: capture.name("marker")?.start(),
            end: text.len(),
        })
    }).collect();
    if entries.is_empty() || !text[..entries[0].start].trim().is_empty() {
        return vec![];
    }
    if entries.windows(2).any(|pair| pair[1].number != pair[0].number + 1) {
        return vec![];
    }
    for index in 0..entries.len().saturating_sub(1) {
        entries[index].end = entries[index + 1].start;
    }
    let dated = entries.iter().filter(|entry| YEAR.is_match(&text[entry.start..entry.end])).count();
    let linked = entries.iter().filter(|entry| DOI.is_match(&text[entry.start..entry.end])).count();
    if dated * 2 < entries.len() || linked < entries.len().min(2) {
        return vec![];
    }
    entries
}
