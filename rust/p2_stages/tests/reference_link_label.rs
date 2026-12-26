#![cfg(feature = "reference-test-hooks")]
use babeldoc_ir_core as ir;
use babeldoc_p2_stages::stages::paragraph_finder::test_reference_link_labels;

fn bounds(x: f64, y: f64, x2: f64, y2: f64) -> ir::FieldValue<ir::types::Box> {
    ir::BoxInit { x: Some(x), y: Some(y), x2: Some(x2), y2: Some(y2) }.into_value()
}
fn paragraph(text: &str, label: &str, layout: i64, x: f64, y: f64) -> ir::FieldValue<ir::types::PdfParagraph> {
    let characters = text.chars().map(|character| ir::PdfCharacterInit { char_unicode: Some(character.to_string()), ..Default::default() }.into_value()).collect();
    ir::PdfParagraphInit { layout_label: Some(label.into()), layout_id: Some(layout), r#box: Some(bounds(x, y, x + text.len() as f64 * 4.0, y + 8.0)),
        pdf_paragraph_composition: vec![ir::PdfParagraphCompositionInit { pdf_line: Some(ir::PdfLineInit { pdf_character: characters, ..Default::default() }.into_value()), ..Default::default() }.into_value()], ..Default::default() }.into_value()
}
fn run(anchor: &str, x: f64, y: f64, layout: i64, crop: Option<(f64, f64, f64, f64)>, previous_label: &str, previous_text: &str) -> String {
    let cropbox = crop.map(|(x, y, x2, y2)| ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Cropbox(ir::DataCropbox {
        r#box: Some(ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Box(ir::DataBox { x: Some(x), y: Some(y), x2: Some(x2), y2: Some(y2) }))))),
    })))));
    let root = ir::Node::new(ir::NodeData::Document(ir::DataDocument { page: vec![ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Page(ir::DataPage { cropbox, ..Default::default() }))))], total_pages: Some(1) }));
    let mut document = ir::Document::from_parts(root, Default::default(), Default::default()).unwrap();
    let mut view = document.view::<ir::ParagraphFinderView>();
    let page = view.document().page_at(&view, 0).unwrap();
    page.set_pdf_paragraph(&mut view, vec![paragraph(previous_text, previous_label, 1, 55.0, 86.0), paragraph(anchor, "plain text", layout, x, y)]).unwrap();
    drop(view);
    test_reference_link_labels(&mut document).unwrap();
    document.artifact().unwrap()["document"]["page"][0]["pdf_paragraph"][1]["layout_label"].as_str().unwrap().to_owned()
}
const CROP: Option<(f64, f64, f64, f64)> = Some((0.0, 0.0, 612.0, 792.0));
const REFERENCE: &str = "3. Reed, C. Title. Journal 3, 50-60 (2022).";

#[test]
fn isolated_reference_link_labels_are_retained_for_review() {
    for anchor in ["Medline", "PubMed"] { assert_eq!(run(anchor, 55.0, 76.0, 1, CROP, "bibliography", REFERENCE), "bibliography_unverified"); }
}

#[test]
fn link_label_requires_exact_text_geometry_and_reference_context() {
    for (anchor, x, y, layout, crop, label, previous) in [
        ("Medline", 55.0, 76.0, 1, None, "bibliography", REFERENCE),
        ("Medline", 55.0, 76.0, 1, Some((0.0, 0.0, f64::NAN, 792.0)), "bibliography", REFERENCE),
        ("Medline", 55.0, 56.0, 1, CROP, "bibliography", REFERENCE),
        ("Medline", 400.0, 76.0, 1, CROP, "bibliography", REFERENCE),
        ("Medline", 55.0, 76.0, 2, CROP, "bibliography", REFERENCE),
        ("Medline discussion", 55.0, 76.0, 1, CROP, "bibliography", REFERENCE),
        ("Medlines", 55.0, 76.0, 1, CROP, "bibliography", REFERENCE),
        ("Medline", 55.0, 76.0, 1, CROP, "plain text", "Ordinary body text."),
        ("Medline", 55.0, 76.0, 1, CROP, "bibliography", "3. Incomplete title."),
    ] { assert_eq!(run(anchor, x, y, layout, crop, label, previous), "plain text"); }
}
