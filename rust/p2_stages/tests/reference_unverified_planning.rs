use babeldoc_p2_stages::translation::llm_only::{plan_batches, ParagraphFacts, ParagraphId};
use babeldoc_p2_stages::shared::bibliography::reference_parts;
use babeldoc_p2_stages::translation::llm_only::{batch_json, interpret_response};
use babeldoc_p2_stages::translation::ordinary_translation::{parse_output, ParsedPart, PlaceholderRegex, RegexMatch, TranslateInput};

struct UnusedRegex;

impl PlaceholderRegex for UnusedRegex {
    type Error = ();
    fn compile(&mut self, _: &str, _: bool) -> Result<u64, ()> { unreachable!() }
    fn matches(&mut self, _: u64, _: &str) -> Result<bool, ()> { unreachable!() }
    fn find_all(&mut self, _: u64, _: &str) -> Result<Vec<RegexMatch>, ()> { unreachable!() }
}

fn paragraph(id: &str, label: &str) -> ParagraphFacts {
    ParagraphFacts {
        debug_id: Some(id.into()),
        unicode: Some("Synthetic paragraph long enough to translate.".into()),
        layout_label: Some(label.into()),
        ..Default::default()
    }
}

#[test]
fn llm_batch_reference_title_and_response_preserve_metadata() {
    let source = "1. Smith, A. Example title. Journal 2, 10-20 (2020). doi:10.1234/synthetic";
    let parts = reference_parts(source, &["Journal".into()]).unwrap();
    let input = TranslateInput { text: parts.title.clone(), placeholders: vec![], original_tokens: vec![], reference: Some(parts) };
    let batch = batch_json(&[(input.text.clone(), Some("bibliography".into()), None)], false);
    assert!(batch.contains("Example title."));
    assert!(!batch.contains("Smith") && !batch.contains("10.1234") && !batch.contains("2020"));
    let translated = interpret_response(r#"[{"id":0,"output":"翻译题名。"}]"#, &[input.text.clone()], false);
    assert_eq!(translated.items.len(), 1);
    let mut removed = vec![];
    let (result, accepted) = parse_output(&mut UnusedRegex, &input, &translated.items[0].output, &[], &mut removed).unwrap();
    assert!(accepted);
    assert_eq!(result, vec![ParsedPart::Text(source.replace("Example title.", "翻译题名。"))]);
    let (result, accepted) = parse_output(&mut UnusedRegex, &input, "译文。 [2] Fake Author, Fake title.", &[], &mut removed).unwrap();
    assert!(!accepted);
    assert_eq!(result, vec![ParsedPart::Text(source.into())]);
}

#[test]
fn unverified_references_are_excluded_from_all_batch_types() {
    let pages = vec![
        vec![paragraph("body-1", "plain text"), paragraph("unknown-1", "bibliography_unverified")],
        vec![paragraph("unknown-2", "bibliography_unverified"), paragraph("body-2", "plain text"),
             paragraph("reference", "bibliography")],
    ];
    let planned = plan_batches(&pages, 1).into_iter()
        .flat_map(|batch| batch.paragraphs).collect::<Vec<_>>();
    assert!(!planned.contains(&ParagraphId { page: 0, index: 1 }));
    assert!(!planned.contains(&ParagraphId { page: 1, index: 0 }));
    assert!(planned.contains(&ParagraphId { page: 0, index: 0 }));
    assert!(planned.contains(&ParagraphId { page: 1, index: 1 }));
    assert!(planned.contains(&ParagraphId { page: 1, index: 2 }));
}
