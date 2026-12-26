use babeldoc_p2_stages::shared::bibliography::reference_parts;

fn check(source: &str, journals: &[&str], expected: Option<(&str, &str)>) {
    let candidates = journals.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    let actual = reference_parts(source, &candidates);
    match expected {
        Some((prefix, title)) => {
            let parts = actual.expect(source);
            assert_eq!(parts.prefix, prefix, "{source}");
            assert_eq!(parts.title, title, "{source}");
            assert_eq!(format!("{}{}{}", parts.prefix, parts.title, parts.suffix), source);
            assert!(!parts.title.contains("2020") && !parts.title.contains("10.1234/"), "{source}");
        }
        None => assert!(actual.is_none(), "{source}: {actual:?}"),
    }
}

#[test]
fn recognizable_author_lists() {
    for (source, prefix) in [
        ("1. Smith, A. Example title. Journal 2, 10-20 (2020). doi:10.1234/synthetic", "1. Smith, A. "),
        ("1. Smith, A., Jones, B. Example title. Journal 2, 10-20 (2020).", "1. Smith, A., Jones, B. "),
        ("1. Smith, A. et al. Example title. Journal 2, 10-20 (2020).", "1. Smith, A. et al. "),
        ("1. Smith,  A.   Example title. Journal 2, 10-20 (2020).", "1. Smith,  A.   "),
        ("1. Sato, K. Example title. Journal 2, 10-20 (2020).", "1. Sato, K. "),
        ("1. Garcia Marquez, G. Example title. Journal 2, 10-20 (2020).", "1. Garcia Marquez, G. "),
        ("Smith, A. (2020). Example title. Journal 2, 10-20.", "Smith, A. (2020). "),
        ("1. A. Smith, B. Jones, Example title. Journal 2, 10-20 (2020).", "1. A. Smith, B. Jones, "),
    ] { check(source, &["Journal"], Some((prefix, "Example title."))); }
}

#[test]
fn unseparated_surname_particles_must_not_enter_title() {
    for source in [
        "1. Smith, A. van der Meer, B. Example title. Journal 2, 10-20 (2020).",
        "1. Smith, A. von Braun, B. Example title. Journal 2, 10-20 (2020).",
        "1. Smith, A. de Silva, B. Example title. Journal 2, 10-20 (2020).",
    ] { check(source, &["Journal"], None); }
}

#[test]
fn uncertain_author_boundaries_are_rejected() {
    for source in [
        "1. Smith, A., Jr. Example title. Journal 2, 10-20 (2020).",
        "1. Smith, A., Sr. Example title. Journal 2, 10-20 (2020).",
        "1. Smith, A., III Example title. Journal 2, 10-20 (2020).",
        "1. Synthetic Research Consortium. Example title. Journal 2, 10-20 (2020).",
        "1. Smith, A.Example title. Journal 2, 10-20 (2020).",
        "1. Smith, A. Journal 2, 10-20 (2020).",
        "1. Smith, A. Example title. Unknown Journal 2, 10-20 (2020).",
    ] { check(source, &["Journal"], None); }
}

#[test]
fn journal_candidates_require_valid_boundaries() {
    let source = "1. Smith, A. Example title. Journal 2, 10-20 (2020).";
    check(source, &[], None);
    check(source, &["Jo"], None);
    check(source, &["Unknown", "Jour nal"], Some(("1. Smith, A. ", "Example title.")));
    check("1. Smith, A. Example title. Journal without volume (2020).", &["Journal"], None);
}

#[test]
fn non_latin_author_boundaries_are_rejected() {
    for source in [
        "1. A. Smith, 张伟, Example title. Journal 2, 10-20 (2020).",
        "1. Smith, A. 张伟, Example title. Journal 2, 10-20 (2020).",
        "1. A. Smith, 山田太郎, Example title. Journal 2, 10-20 (2020).",
        "1. A. Smith, Иванов, Example title. Journal 2, 10-20 (2020).",
        "1. A. Smith, أحمد, Example title. Journal 2, 10-20 (2020).",
        "1. A. Smith, 中文标题. Journal 2, 10-20 (2020).",
    ] { check(source, &["Journal"], None); }
}

#[test]
fn identifiers_in_candidate_title_are_rejected() {
    for source in [
        "1. A. Smith, Contact author@example.org for details. Journal 2, 10-20 (2020).",
        "1. A. Smith, ORCID 0000-0002-1825-0097. Journal 2, 10-20 (2020).",
        "1. A. Smith, See https://example.org/article for details. Journal 2, 10-20 (2020).",
        "1. A. Smith, See www.example.org/article for details. Journal 2, 10-20 (2020).",
        "1. A. Smith, DOI : 10.1234/example. Journal 2, 10-20 (2020).",
    ] { check(source, &["Journal"], None); }
}

#[test]
fn identifiers_in_translated_title_are_rejected() {
    let source = "1. Smith, A. Example title. Journal 2, 10-20 (2020).";
    let parts = reference_parts(source, &["Journal".into()]).expect(source);
    for candidate in [
        "Contact author@example.org",
        "ORCID 0000-0002-1825-0097",
        "See https://example.org/article",
        "See www.example.org/article",
        "DOI : 10.1234/example",
    ] {
        let (rendered, accepted) = parts.render(candidate);
        assert!(!accepted, "identifier accepted: {candidate}");
        assert_eq!(rendered, source);
    }
}

#[test]
fn invented_bibliography_metadata_in_translated_title_is_rejected() {
    let source = "1. Smith, A. Example title. Journal 2, 10-20 (2020).";
    let parts = reference_parts(source, &["Journal".into()]).expect(source);
    for candidate in [
        "译文。 [2] Fake Author, Fake title.",
        "译文。 2. B. Author, Invented title.",
        "译文。 Jones, B. (2021). Invented title.",
        "译文。 Edited by B. Editor.",
    ] {
        assert_eq!(parts.render(candidate), (source.into(), false), "metadata accepted: {candidate}");
    }
}

#[test]
fn ordinary_title_numbers_and_abbreviations_remain_acceptable() {
    let source = "1. Smith, A. Example title. Journal 2, 10-20 (2020).";
    let parts = reference_parts(source, &["Journal".into()]).expect(source);
    for candidate in ["42种细胞的研究。", "A study of [2] cells.", "Dr. Smith and the U.S. study.", "A 2021 study."] {
        assert_eq!(parts.render(candidate), (source.replace("Example title.", candidate), true), "ordinary title rejected: {candidate}");
    }
}
