use std::sync::LazyLock;

use regex::Regex;

static ENTRY_MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?P<marker>\[(?P<bracket>\d{1,4})\])\s+\S|(?P<numeric_marker>(?P<number>\d{1,4})[.)])\s+\p{Lu}").unwrap()
});
static CANDIDATE_MARKER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[(?P<bracket>\d{1,4})\]|(?P<number>\d{1,4})[.)]").unwrap()
});
static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:18|19|20)\d{2}[a-z]?\b").unwrap());
static DOI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b10\.\d{4,9}/\S+").unwrap());
static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b[\p{L}\p{N}._%+\-]+@[\p{L}\p{N}.\-]+\.[\p{L}]{2,}\b").unwrap()
});
static ORCID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:orcid(?:\.org)?[/ :]+)?\d{4}-\d{4}-\d{4}-\d{3}[\dX]\b").unwrap()
});
static URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:https?://|www\.)\S+").unwrap()
});
static DOI_LABEL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bdoi\s*:").unwrap());
static AUTHOR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:[A-Z]\.\s*){1,4}[-\p{L}]").unwrap());
static VOLUME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s+\d+[\s,(]").unwrap());
static AUTHOR_YEAR_START: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?P<author>\p{Lu}[\p{L}'’.-]{1,50}(?:\s+\p{Lu}[\p{L}'’.-]{1,50})*,\s*(?:\p{Lu}\.\s*){1,4})").unwrap()
});
static AUTHOR_YEAR_END: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\((?:18|19|20)\d{2}[a-z]?\)\.\s+").unwrap()
});
static SURNAME_AUTHORS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:\p{Lu}[\p{L}'’.-]+(?:\s+\p{Lu}[\p{L}'’.-]+)*),\s*(?:\p{Lu}\.\s*){1,4}(?:(?:,\s*(?:(?:and|&)\s*)?|(?:and|&)\s*)(?:(?:\p{Lu}[\p{L}'’.-]+|van|von|de)(?:\s+(?:\p{Lu}[\p{L}'’.-]+|van|von|de))*,\s*(?:\p{Lu}\.\s*){1,4}))*(?:,?\s*et\s+al\.\s*)?").unwrap()
});
static AUTHOR_SUFFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:jr\.|sr\.|ii\b|iii\b|iv\b)").unwrap()
});
static AUTHOR_CONTINUATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?i:(?:and|et\s+al|jr|sr|van|von|de|der|del|di|da|la|le|du)\b)|^&|^,|^\p{Lu}[\p{L}'’.-]+(?:\s+\p{Lu}[\p{L}'’.-]+)*,\s*\p{Lu}\.|^(?:\p{Lu}\.\s*)+\p{Lu}[\p{L}'’-]+\b|^(?:\p{Lu}[\p{L}'’-]+\s+){1,5}(?:Organization|Organisation|Institute|Association|Society|Committee|Consortium|University)\b").unwrap()
});
static POSSIBLE_NONLATIN_AUTHOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^[“"‘']?[\p{L}&&[^\p{Latin}]]"#).unwrap()
});
static AUTHOR_YEAR_PUBLICATION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)^.{8,}?\.\s+\p{L}[\p{L}\p{M}\s.&'’()-]{1,120}?\s+\d{1,4}(?:\s*\(\d+\))?\s*[, :]\s*\d+\s*[-–—]\s*\d+\s*\.").unwrap()
});
static AMBIGUOUS_INITIAL_SURNAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:\p{Lu}\.\s*){2,}$").unwrap()
});
static SURNAME_COMMA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\p{Lu}[\p{L}'’-]+,").unwrap()
});
static INITIAL_AUTHOR_PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:\p{Lu}\.\s*){1,4}\p{Lu}[\p{L}'’.-]+(?:\s+\p{Lu}[\p{L}'’.-]+)*,").unwrap()
});
static EDITOR_METADATA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:edited|translated|compiled)\s+by\b|\(\s*(?:eds?|editors?)\.?\s*\)").unwrap()
});
static EMBEDDED_NUMBERED_AUTHOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|\s)(?:\d{1,4}[.)]|\[\d{1,4}\])\s+(?:\p{Lu}\.\s*){1,4}\p{Lu}[\p{L}'’.-]+\s*,").unwrap()
});
static EMBEDDED_AUTHOR_YEAR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|\s)\p{Lu}[\p{L}'’.-]+,\s*(?:\p{Lu}\.\s*){1,4}\((?:18|19|20)\d{2}[a-z]?\)\.\s+").unwrap()
});
static GENERATED_NUMBERED_ENTRY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|\s)(?:\[\d{1,4}\]|\d{1,4}[.)])\s+(?:\p{Lu}\.\s*)*\p{Lu}[\p{L}'’.-]+(?:\s+\p{Lu}[\p{L}'’.-]+){0,3}\s*,").unwrap()
});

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
            && !contains_identifier(candidate)
            && !GENERATED_NUMBERED_ENTRY.is_match(candidate)
            && !EMBEDDED_NUMBERED_AUTHOR.is_match(candidate)
            && !EMBEDDED_AUTHOR_YEAR.is_match(candidate)
            && !EDITOR_METADATA.is_match(candidate);
        let title = if acceptable { candidate } else { &self.title };
        (format!("{}{title}{}", self.prefix, self.suffix), acceptable)
    }
}

fn contains_identifier(text: &str) -> bool {
    DOI.is_match(text) || DOI_LABEL.is_match(text) || EMAIL.is_match(text)
        || ORCID.is_match(text) || URL.is_match(text)
}

pub fn reference_parts(source: &str, journal_candidates: &[String]) -> Option<ReferenceParts> {
    let marker = ENTRY_MARKER.captures(source)
        .and_then(|captures| captures.name("marker").or_else(|| captures.name("numeric_marker")))
        .filter(|marker| source[..marker.start()].trim().is_empty());
    let authors_offset = marker.map_or(0, |marker| marker.end());
    let authors = source[authors_offset..].trim_start();
    if authors == "See supplementary materials." {
        return Some(ReferenceParts {
            prefix: source[..source.len() - authors.len()].to_owned(),
            title: authors.to_owned(),
            suffix: String::new(),
        });
    }
    let authors_start = source.len() - authors.len();
    let author_year = !INITIAL_AUTHOR_PREFIX.is_match(authors)
        && AUTHOR_YEAR_START.find(authors).is_some_and(|found| found.start() == 0);
    let year_before_title = author_year.then(|| AUTHOR_YEAR_END.find(authors).filter(|year| {
        let author_prefix = authors[..year.start()].trim_end().trim_end_matches(',').trim_end();
        year.end() <= 400 && SURNAME_AUTHORS.find(author_prefix).is_some_and(|found| found.end() == author_prefix.len())
    })).flatten();
    let title_start = if author_year {
        if let Some(year) = year_before_title {
            let author_prefix = authors[..year.start()].trim_end().trim_end_matches(',').trim_end();
            if !SURNAME_AUTHORS.find(author_prefix).is_some_and(|found| found.end() == author_prefix.len()) {
                return None;
            }
            authors_start + year.end()
        } else if marker.is_some() {
            let matched = SURNAME_AUTHORS.find(authors)?;
            let end = matched.as_str().trim_end().len();
            let remaining = &authors[end..];
            let title = remaining.trim_start();
            if title.len() == remaining.len() || AUTHOR_CONTINUATION.is_match(title) {
                return None;
            }
            authors_start + end + remaining.len() - title.len()
        } else {
            return None;
        }
    } else {
        if marker.is_none() || !AUTHOR.is_match(authors) {
            return None;
        }
        let mut title_start = None;
        for (position, character) in source.char_indices().filter(|(position, _)| *position >= authors_offset) {
            if character != ',' {
                continue;
            }
            let tail = &source[position + 1..];
            let trimmed = tail.trim_start();
            if AUTHOR.is_match(trimmed) {
                continue;
            }
            if AUTHOR_SUFFIX.is_match(trimmed) {
                return None;
            }
            if trimmed.chars().next().is_some_and(|character| character.is_alphabetic() || matches!(character, '“' | '"')) {
                title_start = Some(position + 1 + tail.len() - trimmed.len());
                break;
            }
        }
        title_start?
    };
    if AUTHOR_SUFFIX.is_match(&source[title_start..]) {
        return None;
    }
    let compact_characters = source.char_indices().filter(|(_, character)| !character.is_whitespace()).collect::<Vec<_>>();
    let compact_source = compact_characters.iter().map(|(_, character)| *character).collect::<String>();
    let mut journal_starts = journal_candidates.iter().flat_map(|journal| {
        let journal = journal.chars().filter(|character| !character.is_whitespace()).collect::<String>();
        if journal.len() < 3 {
            return Vec::new();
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
                && (year_before_title.is_some() || YEAR.is_match(suffix)))
                .then_some(start)
        }).collect::<Vec<_>>()
    }).collect::<Vec<_>>();
    journal_starts.sort_unstable();
    journal_starts.dedup();
    if journal_starts.len() != 1 { return None; }
    let journal_start = journal_starts[0];
    let title = source[title_start..journal_start].trim_end();
    if title.len() < 8 || contains_identifier(title) || AUTHOR_CONTINUATION.is_match(title)
        || POSSIBLE_NONLATIN_AUTHOR.is_match(title) || EDITOR_METADATA.is_match(title)
        || EMBEDDED_NUMBERED_AUTHOR.is_match(title) || EMBEDDED_AUTHOR_YEAR.is_match(title)
        || (AMBIGUOUS_INITIAL_SURNAME.is_match(&source[..title_start]) && SURNAME_COMMA.is_match(title)) {
        return None;
    }
    let title_end = title_start + title.len();
    Some(ReferenceParts {
        prefix: source[..title_start].to_owned(),
        title: title.to_owned(),
        suffix: source[title_end..].to_owned(),
    })
}

pub fn numbered_reference_candidates(text: &str) -> Vec<ReferenceRange> {
    let mut entries = CANDIDATE_MARKER.captures_iter(text).filter_map(|capture| {
        let marker = capture.get(0)?;
        let number = capture.name("number").or_else(|| capture.name("bracket"))?.as_str().parse().ok()?;
        Some(ReferenceRange { number, start: marker.start(), end: text.len() })
    }).collect::<Vec<ReferenceRange>>();
    for index in 0..entries.len().saturating_sub(1) {
        entries[index].end = entries[index + 1].start;
    }
    entries
}

pub fn verified_numbered_reference_ranges(text: &str, journal_candidates: &[String]) -> Vec<ReferenceRange> {
    let markers = ENTRY_MARKER.captures_iter(text).filter_map(|capture| {
        let marker = capture.name("marker").or_else(|| capture.name("numeric_marker"))?;
        let number = capture.name("number").or_else(|| capture.name("bracket"))?.as_str().parse().ok()?;
        Some((marker.start(), number))
    }).collect::<Vec<(usize, usize)>>();
    if markers.is_empty() || markers.len() > 2 || !text[..markers[0].0].trim().is_empty() {
        return Vec::new();
    }
    if markers.windows(2).any(|pair| pair[0].1.checked_add(1) != Some(pair[1].1)) {
        return Vec::new();
    }
    let mut ranges = Vec::new();
    for (index, &(start, number)) in markers.iter().enumerate() {
        let end = markers.get(index + 1).map_or(text.len(), |marker| marker.0);
        if reference_parts(&text[start..end], journal_candidates).is_none() {
            return Vec::new();
        }
        ranges.push(ReferenceRange { number, start, end });
    }
    ranges
}

pub fn reference_ranges(text: &str) -> Vec<ReferenceRange> {
    let mut entries: Vec<ReferenceRange> = ENTRY_MARKER.captures_iter(text).filter_map(|capture| {
        let marker = capture.name("marker").or_else(|| capture.name("numeric_marker"))?;
        let previous = text[..marker.start()].chars().next_back();
        if previous.is_some_and(|character| !character.is_whitespace() && character.is_ascii_digit()) {
            return None;
        }
        Some(ReferenceRange {
            number: capture.name("number").or_else(|| capture.name("bracket"))?.as_str().parse().ok()?,
            start: marker.start(),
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
    if dated * 2 < entries.len()
        || (linked < entries.len().min(2) && !(entries.len() >= 3 && dated * 5 >= entries.len() * 4))
    {
        return vec![];
    }
    entries
}

pub fn author_year_candidates(text: &str) -> Vec<usize> {
    AUTHOR_YEAR_START.captures_iter(text)
        .filter_map(|capture| capture.name("author").map(|author| author.start()))
        .collect()
}

pub fn starts_author_year_reference(text: &str) -> bool {
    let text = text.trim_start();
    AUTHOR_YEAR_START.find(text).is_some_and(|author| author.start() == 0)
        && AUTHOR_YEAR_END.find(text).is_some_and(|year| {
            let prefix = text[..year.start()].trim_end().trim_end_matches(',').trim_end();
            year.end() <= 400 && SURNAME_AUTHORS.find(prefix).is_some_and(|found| found.end() == prefix.len())
        })
}

pub fn author_year_reference_evidence(text: &str) -> bool {
    let mut remaining = text.trim_start();
    let mut count = 0;
    while !remaining.is_empty() {
        if !starts_author_year_reference(remaining) {
            return false;
        }
        let Some(year) = AUTHOR_YEAR_END.find(remaining) else { return false };
        let after_year = &remaining[year.end()..];
        let Some(publication) = AUTHOR_YEAR_PUBLICATION.find(after_year) else { return false };
        let entry = &after_year[..publication.end()];
        if DOI.is_match(entry) || YEAR.is_match(entry) || AUTHOR_CONTINUATION.is_match(entry)
            || entry.to_ascii_lowercase().contains("doi:") {
            return false;
        }
        remaining = after_year[publication.end()..].trim_start();
        count += 1;
    }
    count >= 2
}
