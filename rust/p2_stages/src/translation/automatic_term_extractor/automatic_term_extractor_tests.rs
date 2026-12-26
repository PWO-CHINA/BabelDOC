use super::*;

#[test]
fn bibliography_layouts_are_excluded_from_term_batches() {
    assert!(is_bibliography_layout(Some("bibliography")));
    assert!(is_bibliography_layout(Some("bibliography_unverified")));
    assert!(!is_bibliography_layout(Some("plain text")));
    assert!(!is_bibliography_layout(None));

    let paragraph = |text: &str, label| TermParagraphFacts {
        debug_id: Some("synthetic".into()),
        unicode: Some(text.into()),
        bibliography: is_bibliography_layout(label),
        ..Default::default()
    };
    let facts = vec![
        paragraph("ordinary before", Some("plain text")),
        paragraph("private reference one", Some("bibliography")),
        paragraph("private reference two", Some("bibliography_unverified")),
        paragraph("ordinary after", None),
    ];
    let mut tracking = TermTracking {
        page: vec![TrackingPage::default()],
    };
    let (batches, skipped) = plan_page(0, &facts, "zh", &[], &mut tracking);
    assert_eq!(skipped, 2);
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0].paragraphs, vec!["ordinary before", "ordinary after"]);
    assert!(!batches[0].prompt.contains("private reference"));
    record_input(&mut tracking, &batches[0]);
    assert!(!tracking.to_json().contains("private reference"));
}
