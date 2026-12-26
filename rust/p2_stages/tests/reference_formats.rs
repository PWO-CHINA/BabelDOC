use babeldoc_p2_stages::shared::bibliography::{numbered_reference_candidates, reference_parts, starts_author_year_reference, verified_numbered_reference_ranges};

fn journals() -> Vec<String> {
    vec!["Journal of Synthetic Studies".into()]
}

#[test]
fn surname_title_and_metadata_are_preserved() {
    let source = "12. Smith, A. B. A study of 42 synthetic cells. Journal of Synthetic Studies 12, 10-20 (2020). doi:10.1234/example";
    let parts = reference_parts(source, &journals()).unwrap();
    assert_eq!(parts.prefix, "12. Smith, A. B. ");
    assert_eq!(parts.title, "A study of 42 synthetic cells.");
    assert_eq!(parts.render("Translated title.").0, source.replace(&parts.title, "Translated title."));
    assert_eq!(parts.render("").0, source);
}

#[test]
fn ambiguous_authors_and_missing_title_are_not_translated() {
    for source in [
        "1. Smith, A., Jr., A synthetic study. Journal of Synthetic Studies 12, 1-2 (2020).",
        "1. Smith, A., Jones, B. A synthetic study. Journal of Synthetic Studies 12, 1-2 (2020).",
        "1. Smith, A. et al. A synthetic study. Journal of Synthetic Studies 12, 1-2 (2020).",
        "1. Smith, A. Journal of Synthetic Studies 12, 1-2 (2020).",
        "1. Smith, A. A synthetic study. Unknown Journal 12, 1-2 (2020).",
    ] {
        if let Some(parts) = reference_parts(source, &journals()) {
            assert!(parts.title.starts_with("A synthetic study"), "{source}");
            assert!(parts.prefix.contains("Smith, A."));
            if source.contains("Jr.") { assert!(parts.prefix.contains("Jr.")); }
            if source.contains("Jones") { assert!(parts.prefix.contains("Jones, B.")); }
            if source.contains("et al.") { assert!(parts.prefix.contains("et al.")); }
        }
    }
}

#[test]
fn trusted_context_helper_requires_complete_verified_entries() {
    let first = "1. Smith, A. A synthetic study of 42 cells. Journal of Synthetic Studies 12, 1-2 (2020). ";
    let second = "2. Jones, B. Another synthetic study. Journal of Synthetic Studies 13, 3-4 (2021).";
    assert_eq!(verified_numbered_reference_ranges(first, &journals()).len(), 1);
    let combined = format!("{first}{second}");
    let ranges = verified_numbered_reference_ranges(&combined, &journals());
    assert_eq!(ranges.iter().map(|range| range.number).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(ranges.iter().map(|range| &combined[range.start..range.end]).collect::<String>(), combined);
    assert!(verified_numbered_reference_ranges("1. Read the article. 2. Write a summary in 2020.", &journals()).is_empty());
    assert!(verified_numbered_reference_ranges(&format!("{first}3. Jones, B. Another synthetic study. Journal of Synthetic Studies 13, 3-4 (2021)."), &journals()).is_empty());
    assert!(verified_numbered_reference_ranges("1. Read the document. Journal of Synthetic Studies 12, 1-2 (2020).", &journals()).is_empty());
}

#[test]
fn suspected_author_year_requires_a_complete_author_prefix() {
    assert!(starts_author_year_reference("Smith, A. and Jones, B. (2020). A synthetic study."));
    assert!(!starts_author_year_reference("Smith, A. discussed the findings (2020). A synthetic study."));
    assert!(!starts_author_year_reference("Ordinary text (2020). More text."));
}

#[test]
fn numbered_candidates_preserve_unfiltered_byte_offsets() {
    let source = "前文 7. Smith, A. 2020. A title. [9] lower case 10. Next";
    let ranges = numbered_reference_candidates(source);
    assert_eq!(ranges.iter().map(|range| range.number).collect::<Vec<_>>(), vec![7, 2020, 9, 10]);
    assert_eq!(ranges.iter().map(|range| &source[range.start..range.end]).collect::<Vec<_>>(),
        vec!["7. Smith, A. ", "2020. A title. ", "[9] lower case ", "10. Next"]);
    assert!(numbered_reference_candidates("No numbered candidates").is_empty());
}

#[test]
fn numbered_candidates_include_adjacent_markers_without_consuming_text() {
    let source = "[61]Smith[62][63]Jones 64.65)Next";
    let ranges = numbered_reference_candidates(source);
    assert_eq!(ranges.iter().map(|range| range.number).collect::<Vec<_>>(), vec![61, 62, 63, 64, 65]);
    assert_eq!(ranges.iter().map(|range| &source[range.start..range.end]).collect::<Vec<_>>(),
        vec!["[61]Smith", "[62]", "[63]Jones ", "64.", "65)Next"]);
}

#[test]
fn et_al_and_ampersand_author_lists_preserve_every_author() {
    for (source, prefix, title) in [
        ("14. Patel, S. et al. Full-length synthetic sequences. Journal of Synthetic Studies 12, 101-110 (2020). doi:10.1234/example", "14. Patel, S. et al. ", "Full-length synthetic sequences."),
        ("15. Smith, R., Jones, G., Brown, M. I., & Taylor, C. Synthetic tools for sequencing. Journal of Synthetic Studies 13, 201-210 (2021).", "15. Smith, R., Jones, G., Brown, M. I., & Taylor, C. ", "Synthetic tools for sequencing."),
    ] {
        let parts = reference_parts(source, &journals()).expect("clear author and journal boundaries");
        assert_eq!(parts.prefix, prefix);
        assert_eq!(parts.title, title);
        assert_eq!(parts.render("Translated title.").0, source.replace(title, "Translated title."));
    }
}

#[test]
fn journal_immediately_after_authors_never_becomes_a_title() {
    for source in [
        "16. Patel, S. et al. Journal of Synthetic Studies 12, 101-110 (2020).",
        "17. Smith, R., Jones, G., & Taylor, C. Journal of Synthetic Studies 13, 201-210 (2021).",
        "18. Patel, S. et al. Journal of Synthetic Studies 12, 101-110 (2020). doi:10.1234/example",
    ] {
        assert!(reference_parts(source, &journals()).is_none(), "{source}");
    }
}
