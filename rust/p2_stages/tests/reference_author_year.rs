use babeldoc_p2_stages::shared::bibliography::{author_year_reference_evidence, reference_parts};

const FIRST: &str = "Smith, A. and Jones, B. (2020). A synthetic study of cells. Journal of Synthetic Research 12, 101-110. ";
const SECOND: &str = "Taylor, C. (2021). Another synthetic investigation. Journal of Example Studies 13(2), 201-210.";

#[test]
fn consecutive_complete_entries_are_evidence() {
    assert!(author_year_reference_evidence(&format!("{FIRST}{SECOND}")));
    assert!(!author_year_reference_evidence(FIRST));
    assert!(!author_year_reference_evidence(&format!("fragment. {FIRST}{SECOND}")));
    assert!(!author_year_reference_evidence(&format!("{FIRST}{SECOND} trailing fragment")));
}

#[test]
fn prose_and_ambiguous_author_boundaries_are_not_evidence() {
    assert!(!author_year_reference_evidence("In 2020 measurements reached 12, 101-110. In 2021 measurements reached 13, 201-210."));
    assert!(!author_year_reference_evidence(&format!("Smith, A. discussed results (2020). A synthetic study. Journal of Example Studies 12, 101-110. {SECOND}")));
    assert!(!author_year_reference_evidence(&format!("Smith, A. Garcia Marquez, B. (2020). A synthetic study. Journal of Example Studies 12, 101-110. {SECOND}")));
}

#[test]
fn ambiguous_metadata_is_never_a_title() {
    for source in [
        "1. Smith, A. Garcia Marquez, B. Example title. Journal 2, 10-20 (2020).",
        "1. Smith, A. B. Jones, Example title. Journal 2, 10-20 (2020).",
        "1. Smith, A. World Health Organization. Example title. Journal 2, 10-20 (2020).",
        "1. Smith, A. Understanding 10.1234/example in practice. Journal 2, 10-20 (2020).",
    ] {
        assert!(reference_parts(source, &["Journal".into()]).is_none());
    }
}

#[test]
fn possible_authors_and_identifiers_are_not_submitted_as_titles() {
    for source in [
        "1. Smith, A. 李 明. Example title. Journal 2, 10-20 (2020).",
        "1. Smith, A. Contact alice@example.org for data. Journal 2, 10-20 (2020).",
        "1. Smith, A. Data for ORCID 0000-0002-1825-0097. Journal 2, 10-20 (2020).",
    ] {
        assert!(reference_parts(source, &["Journal".into()]).is_none());
    }
}

#[test]
fn edited_and_merged_entries_are_not_titles() {
    for source in [
        "1. A. Author, A valid title. Edited by B. Editor. Journal 2, 10-20 (2020).",
        "Smith, A. (2020). A first title. Journal 2, 10-20. Jones, B. (2021). A second title. Journal 3, 30-40.",
    ] {
        assert!(reference_parts(source, &["Journal".into()]).is_none());
    }
}

#[test]
fn multiple_possible_journal_boundaries_are_rejected() {
    let source = "Smith, A. (2020). A synthetic title. Journal 2, 10-20. Journal 3, 30-40.";
    assert!(reference_parts(source, &["Journal".into()]).is_none());
}
