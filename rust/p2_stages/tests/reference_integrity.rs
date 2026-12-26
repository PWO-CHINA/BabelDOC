use std::sync::Arc;

use babeldoc_ir_core as ir;
use babeldoc_p2_stages::shared::formula_helper::FontCoverage;
use babeldoc_p2_stages::stages::{styles_and_formulas, styles_and_formulas_config::StylesAndFormulasConfig};
use babeldoc_p2_stages::{NoopCancellation, NoopProgress, StageContext};

struct CompleteCoverage;

impl FontCoverage for CompleteCoverage {
    fn has_char(&self, _: &str) -> bool {
        true
    }
}

fn bounds() -> ir::FieldValue<ir::types::Box> {
    ir::BoxInit { x: Some(0.0), y: Some(0.0), x2: Some(20.0), y2: Some(10.0) }.into_value()
}

fn characters(text: &str) -> Vec<ir::FieldValue<ir::types::PdfCharacter>> {
    text.chars().map(|character| ir::PdfCharacterInit {
        char_unicode: Some(character.to_string()),
        r#box: Some(bounds()),
        visual_bbox: Some(ir::VisualBboxInit { r#box: Some(bounds()) }.into_value()),
        pdf_style: Some(ir::PdfStyleInit {
            font_id: Some("regular".into()),
            font_size: Some(10.0),
            ..Default::default()
        }.into_value()),
        ..Default::default()
    }.into_value()).collect()
}

fn formula(text: &str) -> ir::FieldValue<ir::types::PdfParagraphComposition> {
    ir::PdfParagraphCompositionInit {
        pdf_formula: Some(ir::PdfFormulaInit {
            pdf_character: characters(text),
            r#box: Some(bounds()),
            line_id: Some(0),
            ..Default::default()
        }.into_value()),
        ..Default::default()
    }.into_value()
}

fn text(text: &str) -> ir::FieldValue<ir::types::PdfParagraphComposition> {
    ir::PdfParagraphCompositionInit {
        pdf_line: Some(ir::PdfLineInit {
            pdf_character: characters(text),
            r#box: Some(bounds()),
            ..Default::default()
        }.into_value()),
        ..Default::default()
    }.into_value()
}

fn document(compositions: Vec<ir::FieldValue<ir::types::PdfParagraphComposition>>) -> ir::Document {
    let root = ir::Node::new(ir::NodeData::Document(ir::DataDocument {
        page: vec![ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Page(Default::default()))))],
        total_pages: Some(1),
    }));
    let mut document = ir::Document::from_parts(root, Default::default(), Default::default()).unwrap();
    {
        let mut view = document.view::<ir::ParagraphFinderView>();
        let page = view.document().page_at(&view, 0).unwrap();
        page.set_pdf_paragraph(&mut view, vec![ir::PdfParagraphInit {
            pdf_paragraph_composition: compositions,
            unicode: Some("10.1038/nmeth.4402".into()),
            ..Default::default()
        }.into_value()]).unwrap();
    }
    document
}

fn collect_text(value: &serde_json::Value, output: &mut String) {
    match value {
        serde_json::Value::Object(values) => {
            if let Some(character) = values.get("char_unicode").and_then(serde_json::Value::as_str) {
                output.push_str(character);
            } else {
                for child in values.values() {
                    collect_text(child, output);
                }
            }
        }
        serde_json::Value::Array(values) => {
            for child in values {
                collect_text(child, output);
            }
        }
        _ => {}
    }
}

fn process(compositions: Vec<ir::FieldValue<ir::types::PdfParagraphComposition>>) -> String {
    let mut document = document(compositions);
    let config = StylesAndFormulasConfig {
        formula_matcher: None,
        font_mapper: Arc::new(CompleteCoverage),
        character_pattern_hits: None,
        font_pattern_hits: None,
        skip_formula_offset_calculation: true,
        ocr_workaround: false,
        remove_non_formula_lines: false,
        figure_table_protection_threshold: None,
        non_formula_line_iou_threshold: None,
    };
    let mut context = StageContext::new(&NoopCancellation, &NoopProgress);
    styles_and_formulas::process(&config, &mut document, &mut context).unwrap();
    let artifact = document.artifact().unwrap();
    let mut output = String::new();
    collect_text(&artifact["document"]["page"][0]["pdf_paragraph"][0]["pdf_paragraph_composition"], &mut output);
    output
}

#[test]
fn overlapping_numeric_groups_do_not_cross_doi_text() {
    assert_eq!(process(vec![formula("10"), text("."), formula("1038"), text("/nmeth."), formula("4402")]), "10.1038/nmeth.4402");
}

#[test]
fn adjacent_formula_groups_preserve_order() {
    assert_eq!(process(vec![formula("12"), formula("34")]), "1234");
}

#[test]
fn citation_ranges_keep_supplementary_entries_and_doi_numbers_separate() {
    let source = "18. A. Researcher, First title. Journal 2 (2020). doi:10.1234/example.1 19. See supplementary materials. 20. B. Author, Other title. Journal 3 (2021). doi:10.1234/example.2";
    let ranges = babeldoc_p2_stages::shared::bibliography::reference_ranges(source);
    assert_eq!(ranges.iter().map(|range| range.number).collect::<Vec<_>>(), vec![18, 19, 20]);
    assert_eq!(ranges.iter().map(|range| &source[range.start..range.end]).collect::<String>(), source);
}

#[test]
fn numbered_instructions_are_not_citations() {
    assert!(babeldoc_p2_stages::shared::bibliography::reference_ranges("1. Open the file. 2. Select the language. 3. Translate.").is_empty());
    assert!(babeldoc_p2_stages::shared::bibliography::reference_ranges("In the study 1. A. Author wrote in 2020 doi:10.1234/example").is_empty());
}

#[test]
fn discontinuous_citation_numbers_are_not_silently_split() {
    let source = "1. A. Author, Title (2020). doi:10.1234/first 3. B. Author, Title (2021). doi:10.1234/third";
    assert!(babeldoc_p2_stages::shared::bibliography::reference_ranges(source).is_empty());
}

#[test]
fn only_the_title_is_exposed_to_translation() {
    let source = "18. A. Researcher, B. Author, A title with clear boundaries. J. Example 26, 81–94 (2020). doi:10.1234/example Medline";
    let parts = babeldoc_p2_stages::shared::bibliography::reference_parts(source, &["J. Example".into()]).unwrap();
    assert_eq!(parts.title, "A title with clear boundaries.");
    assert_eq!(parts.render("具有明确边界的题名。"), ("18. A. Researcher, B. Author, 具有明确边界的题名。 J. Example 26, 81–94 (2020). doi:10.1234/example Medline".into(), true));
    assert_eq!(parts.render("").0, source);
    assert_eq!(parts.render("New title\n99. Forged entry").0, source);
    assert_eq!(parts.render("doi:10.9999/forged").0, source);
}

#[test]
fn ambiguous_title_boundaries_are_not_guessed() {
    assert!(babeldoc_p2_stages::shared::bibliography::reference_parts("20. Unrecognized reference format.", &[]).is_none());
    assert!(babeldoc_p2_stages::shared::bibliography::reference_parts("1. A. Author, A title. Journal 2 (2020). doi:10.1234/example", &[]).is_none());
}

#[test]
fn embedded_editor_and_second_reference_are_not_sent_as_title() {
    for source in [
        "1. A. Author, A valid title. B. Editor (ed.). Journal 2 (2020).",
        "1. A. Author, First title. 2. B. Author, Second title. Journal 2 (2020).",
    ] {
        assert!(babeldoc_p2_stages::shared::bibliography::reference_parts(source, &["Journal".into()]).is_none());
    }
    let source = "1. A. Author, Dr. Smith and the U.S. study. Journal 2 (2020).";
    assert_eq!(babeldoc_p2_stages::shared::bibliography::reference_parts(source, &["Journal".into()]).unwrap().title, "Dr. Smith and the U.S. study.");
}

#[test]
fn merged_author_year_references_do_not_expose_second_author() {
    let source = "Smith, A. (2019). First title. Earlier Journal 1, 1-2. Jones, B. (2020). Second title. Journal 2, 3-4.";
    assert!(babeldoc_p2_stages::shared::bibliography::reference_parts(source, &["Journal".into()]).is_none());
}

#[test]
fn pdf_line_breaks_do_not_require_whitespace_before_number() {
    let source = "1. A. Author, First title (2020). doi:10.1234/first Medline2. B. Author, Second title (2021). doi:10.1234/second";
    let ranges = babeldoc_p2_stages::shared::bibliography::reference_ranges(source);
    assert_eq!(ranges.len(), 2);
    assert_eq!(ranges.iter().map(|range| &source[range.start..range.end]).collect::<String>(), source);
}

#[test]
fn journal_linebreaks_and_lowercase_titles_remain_unambiguous() {
    let source = "34. M. Author, edgeR: A package for analysis. J. Am. Soc. Nephrol. 26, 139–140 (2010). doi:10.1234/example";
    let parts = babeldoc_p2_stages::shared::bibliography::reference_parts(source, &["J. Am. Soc.Nephrol.".into()]).unwrap();
    assert_eq!(parts.title, "edgeR: A package for analysis.");
    assert_eq!(parts.render(&parts.title).0, source);
}

#[test]
fn consortium_authors_are_not_sent_as_title() {
    let source = "1. W. Author, L. Author; A Committee (AC), A standard nomenclature. Kidney Int. 33, 1–7 (1988). doi:10.1234/example";
    let parts = babeldoc_p2_stages::shared::bibliography::reference_parts(source, &["Kidney Int.".into()]).unwrap();
    assert_eq!(parts.title, "A standard nomenclature.");
    assert!(parts.prefix.contains("A Committee (AC)"));
}

#[test]
fn supplementary_note_keeps_its_number() {
    let parts = babeldoc_p2_stages::shared::bibliography::reference_parts("20. See supplementary materials.", &[]).unwrap();
    assert_eq!(parts.render("请参见补充材料。").0, "20. 请参见补充材料。");
}

#[test]
fn numbered_references_without_dois_are_split() {
    let source = "32. Smith, A. A study of cells. Nature 12, 10–20 (2014). 33. Jones, B. Another title. Science 3, 40–50 (2017). 34. White, C. Third title. Cell 4, 50–60 (2020).";
    let ranges = babeldoc_p2_stages::shared::bibliography::reference_ranges(source);
    assert_eq!(ranges.iter().map(|range| range.number).collect::<Vec<_>>(), vec![32, 33, 34]);
    assert_eq!(ranges.iter().map(|range| &source[range.start..range.end]).collect::<String>(), source);
}

#[test]
fn bracket_references_can_start_with_digits_and_lowercase() {
    let source = "[42] 10x Genomics announces a new product 2018. [43] A. Author, Nature 2019, 12, 50. [44] presented at a conference 2020.";
    let ranges = babeldoc_p2_stages::shared::bibliography::reference_ranges(source);
    assert_eq!(ranges.iter().map(|range| range.number).collect::<Vec<_>>(), vec![42, 43, 44]);
}

#[test]
fn author_year_reference_exposes_only_the_title() {
    let source = "Smith, A. B. and Jones, C. (1994). A study of cells. Development 120, 613-620.";
    let parts = babeldoc_p2_stages::shared::bibliography::reference_parts(source, &["Development".into()]).unwrap();
    assert_eq!(parts.prefix, "Smith, A. B. and Jones, C. (1994). ");
    assert_eq!(parts.title, "A study of cells.");
    assert_eq!(parts.render("细胞研究。").0, "Smith, A. B. and Jones, C. (1994). 细胞研究。 Development 120, 613-620.");
}

#[test]
fn author_suffix_is_never_treated_as_a_title() {
    let source = "1. A. Smith, Jr., A study of cells. Journal 2 (2020). doi:10.1234/example";
    let parts = babeldoc_p2_stages::shared::bibliography::reference_parts(source, &["Journal".into()]);
    assert!(parts.is_none() || parts.unwrap().prefix.contains("Jr."));
}
