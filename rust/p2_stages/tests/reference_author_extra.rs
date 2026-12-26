use babeldoc_p2_stages::shared::bibliography::reference_parts;

fn protected(source: &str, author_end: &str) {
    if let Some(parts) = reference_parts(source, &["Journal".into()]) {
        assert!(parts.prefix.contains(author_end), "author leaked: {parts:?}");
        assert_eq!(format!("{}{}{}", parts.prefix, parts.title, parts.suffix), source);
        let (rendered, accepted) = parts.render("Translated title.");
        assert!(accepted);
        assert_eq!(rendered, format!("{}Translated title.{}", parts.prefix, parts.suffix));
    }
}

#[test]
fn unseparated_compound_surname() {
    protected("1. Smith, A. Garcia Marquez, B. Example title. Journal 2, 10-20 (2020).", "Garcia Marquez, B.");
}

#[test]
fn mixed_surname_then_initial_first() {
    protected("1. Smith, A. B. Jones, Example title. Journal 2, 10-20 (2020).", "B. Jones");
}

#[test]
fn mixed_initial_first_then_surname_first() {
    protected("1. A. Smith, Jones, B. Example title. Journal 2, 10-20 (2020).", "Jones, B.");
}

#[test]
fn corporate_author_after_person() {
    protected("1. Smith, A. World Health Organization. Example title. Journal 2, 10-20 (2020).", "World Health Organization.");
}

#[test]
fn corporate_author_alone() {
    protected("1. World Health Organization. Example title. Journal 2, 10-20 (2020).", "World Health Organization.");
}

#[test]
fn suffix_followed_by_second_author() {
    protected("1. Smith, A., Jr., Jones, B. Example title. Journal 2, 10-20 (2020).", "Jones, B.");
}

#[test]
fn roman_suffix_without_comma() {
    protected("1. Smith, A. III. Example title. Journal 2, 10-20 (2020).", "III.");
}

#[test]
fn doi_in_title_must_not_be_sent_to_translator() {
    let source = "1. Smith, A. Understanding 10.1234/example in practice. Journal 2, 10-20 (2020).";
    if let Some(parts) = reference_parts(source, &["Journal".into()]) {
        assert!(!parts.title.contains("10.1234/example"), "DOI leaked: {parts:?}");
        assert!(format!("{}{}", parts.prefix, parts.suffix).contains("10.1234/example"));
    }
}

#[test]
fn name_in_title_remains_title_and_metadata_survives() {
    let source = "1. Smith, A. The Garcia Marquez method. Journal 2, 10-20 (2020). doi:10.1234/abc";
    if let Some(parts) = reference_parts(source, &["Journal".into()]) {
        assert!(parts.title.contains("Garcia Marquez"), "title misclassified: {parts:?}");
        assert!(parts.suffix.contains("doi:10.1234/abc"), "metadata lost: {parts:?}");
        assert_eq!(format!("{}{}{}", parts.prefix, parts.title, parts.suffix), source);
    }
}

#[test]
fn doi_in_translation_is_rejected_without_metadata_loss() {
    let source = "1. Smith, A. Example title. Journal 2, 10-20 (2020). doi:10.1234/abc";
    if let Some(parts) = reference_parts(source, &["Journal".into()]) {
        let (rendered, accepted) = parts.render("Title 10.9999/injected");
        assert!(!accepted);
        assert_eq!(rendered, source);
    }
}
