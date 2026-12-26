#![cfg(feature = "reference-test-hooks")]

use babeldoc_ir_core as ir;
use babeldoc_p2_stages::stages::paragraph_finder::test_cross_page_fragments;
use babeldoc_p2_stages::stages::paragraph_finder_inputs::RandomDebugIdSource;

fn bounds(x: f64, y: f64, x2: f64, y2: f64) -> ir::FieldValue<ir::types::Box> {
    ir::BoxInit { x: Some(x), y: Some(y), x2: Some(x2), y2: Some(y2) }.into_value()
}

fn paragraph(text: &str, label: &str, x: f64, y: f64) -> ir::FieldValue<ir::types::PdfParagraph> {
    paragraph_with_box(text, label, x, y, Some((x, y, x + text.chars().count() as f64 * 4.0, y + 10.0)))
}

fn paragraph_with_box(text: &str, label: &str, x: f64, y: f64, paragraph_box: Option<(f64, f64, f64, f64)>) -> ir::FieldValue<ir::types::PdfParagraph> {
    let characters = text.chars().enumerate().map(|(index, character)| {
        let left = x + index as f64 * 4.0;
        ir::PdfCharacterInit { char_unicode: Some(character.to_string()), r#box: Some(bounds(left, y, left + 4.0, y + 10.0)),
            visual_bbox: Some(ir::VisualBboxInit { r#box: Some(bounds(left, y, left + 4.0, y + 10.0)) }.into_value()),
            ..Default::default() }.into_value()
    }).collect();
    ir::PdfParagraphInit { layout_label: Some(label.into()), layout_id: matches!(label, "header" | "page_header" | "page_header_hybrid").then_some(42), r#box: paragraph_box.map(|(x, y, x2, y2)| bounds(x, y, x2, y2)),
        pdf_paragraph_composition: vec![ir::PdfParagraphCompositionInit { pdf_line: Some(ir::PdfLineInit {
            pdf_character: characters, ..Default::default()
        }.into_value()), ..Default::default() }.into_value()], ..Default::default() }.into_value()
}

fn debug_paragraph() -> ir::FieldValue<ir::types::PdfParagraph> {
    ir::PdfParagraphInit { xobj_id: Some(-1), unicode: Some("plain text".into()), r#box: Some(bounds(53.0, 712.0, 280.0, 717.0)),
        pdf_paragraph_composition: vec![ir::PdfParagraphCompositionInit { pdf_same_style_unicode_characters: Some(
            ir::PdfSameStyleUnicodeCharactersInit { unicode: Some("plain text".into()), debug_info: Some(true), ..Default::default() }.into_value()),
            ..Default::default() }.into_value()], ..Default::default() }.into_value()
}

fn run(crops: [Option<(f64, f64, f64, f64)>; 2], fragment: &str, next: &str, first_y: f64, fragment_y: f64, following_y: f64, fragment_x: f64, intermediate: bool, leading: Option<&str>) -> Vec<Vec<String>> {
    let pages = crops.into_iter().map(|crop| ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Page(ir::DataPage {
        cropbox: crop.map(|(x, y, x2, y2)| ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Cropbox(ir::DataCropbox {
            r#box: Some(ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Box(ir::DataBox { x: Some(x), y: Some(y), x2: Some(x2), y2: Some(y2) }))))),
        }))))), ..Default::default()
    }))))).collect();
    let root = ir::Node::new(ir::NodeData::Document(ir::DataDocument { page: pages, total_pages: Some(2) }));
    let mut document = ir::Document::from_parts(root, Default::default(), Default::default()).unwrap();
    let mut view = document.view::<ir::ParagraphFinderView>();
    let first = view.document().page_at(&view, 0).unwrap();
    first.set_pdf_paragraph(&mut view, vec![paragraph("3. Reed, C. A title that continues", "bibliography", 55.0, first_y)]).unwrap();
    let second = view.document().page_at(&view, 1).unwrap();
    let mut paragraphs = Vec::new();
    if let Some(label) = leading {
        if label == "debug" { for _ in 0..7 { paragraphs.push(debug_paragraph()); } }
        else if label == "debug_header" { paragraphs.push(debug_paragraph()); paragraphs.push(paragraph("Page header or prior body.", "header", 55.0, 750.0)); }
        else if label == "header_debug" { paragraphs.push(paragraph("Page header or prior body.", "header", 55.0, 750.0)); paragraphs.push(debug_paragraph()); }
        else if label == "two_headers" { paragraphs.push(paragraph("Page header or prior body.", "header", 55.0, 750.0)); paragraphs.push(paragraph("Other header.", "header", 55.0, 735.0)); }
        else if label == "missing_box" { paragraphs.push(paragraph_with_box("Page header or prior body.", "header", 55.0, 750.0, None)); }
        else if label == "nan_box" { paragraphs.push(paragraph_with_box("Page header or prior body.", "header", 55.0, 750.0, Some((f64::NAN, 750.0, 155.0, 760.0)))); }
        else if label == "tall_header" { paragraphs.push(paragraph_with_box("Page header or prior body.", "header", 55.0, 750.0, Some((55.0, 713.0, 155.0, 760.0)))); }
        else if label == "threshold_header" { paragraphs.push(paragraph_with_box("Page header or prior body.", "header", 55.0, 750.0, Some((55.0, 713.0, 155.0, 723.0)))); }
        else if label == "below_threshold" { paragraphs.push(paragraph_with_box("Page header or prior body.", "header", 55.0, 750.0, Some((55.0, 712.79, 155.0, 722.79)))); }
        else if matches!(label, "wrong_layout" | "outside_layout" | "nan_layout" | "wrong_id") { paragraphs.push(paragraph("Page header or prior body.", "header", 55.0, 750.0)); }
        else if label == "low_header" { paragraphs.push(paragraph("Page header or prior body.", "header", 55.0, 710.0)); }
        else if label == "unmatched_header" { paragraphs.push(paragraph("Page header or prior body.", "header", 55.0, 750.0)); }
        else { paragraphs.push(paragraph("Page header or prior body.", label, 55.0, 750.0)); }
    }
    paragraphs.push(paragraph(fragment, "abandon", fragment_x, fragment_y));
    if intermediate { paragraphs.push(paragraph("Appendix", "title", 55.0, following_y + 12.0)); }
    paragraphs.push(paragraph(next, "bibliography", 55.0, following_y));
    paragraphs.push(paragraph("Ordinary body text discusses laboratory measurements.", "abandon", 55.0, 590.0));
    second.set_pdf_paragraph(&mut view, paragraphs).unwrap();
    drop(view);
    {
        let mut layout_view = document.view::<ir::LayoutParserView>();
        let page = layout_view.document().page_at(&layout_view, 1).unwrap();
        if let Some(label) = leading.filter(|label| matches!(*label, "header" | "page_header" | "page_header_hybrid" | "debug_header" | "header_debug" | "two_headers" | "missing_box" | "nan_box" | "tall_header" | "threshold_header" | "below_threshold" | "wrong_layout" | "outside_layout" | "nan_layout" | "wrong_id")) {
            let class = if label == "wrong_layout" { "plain text" } else if label.starts_with("page_header") { label } else { "header" };
            let (x, y, x2, y2) = match label {
                "outside_layout" => (54.0, 749.0, 700.0, 761.0),
                "nan_layout" => (f64::NAN, 749.0, 200.0, 761.0),
                "tall_header" | "threshold_header" | "below_threshold" => (54.0, 710.0, 200.0, 761.0),
                _ => (54.0, 749.0, 200.0, 761.0),
            };
            page.set_page_layout(&mut layout_view, vec![ir::PageLayoutInit { id: Some(if label == "wrong_id" { 41 } else { 42 }), class_name: Some(class.into()),
                r#box: Some(bounds(x, y, x2, y2)), ..Default::default() }.into_value()]).unwrap();
        }
    }
    test_cross_page_fragments(&mut document, 2, &mut RandomDebugIdSource).unwrap();
    let artifact = document.artifact().unwrap();
    artifact["document"]["page"].as_array().unwrap().iter().map(|page| page["pdf_paragraph"].as_array().unwrap().iter()
        .map(|paragraph| paragraph["layout_label"].as_str().unwrap_or("").to_owned()).collect()).collect()
}

const CROP: Option<(f64, f64, f64, f64)> = Some((0.0, 0.0, 612.0, 792.0));
const FRAGMENT: &str = "across pages. Journal 3, 50-60 (2022).";
const NEXT: &str = "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023).";

#[test]
fn real_shape_quarantines_fragment_but_not_body() {
    let result = run([CROP, CROP], FRAGMENT, NEXT, 98.0, 700.0, 686.0, 55.0, false, None);
    assert_eq!(result, vec![vec!["bibliography_unverified"], vec!["bibliography_unverified", "bibliography", "abandon"]]);
}

#[test]
fn abandon_requires_both_page_boxes_and_evidence() {
    for crops in [[None, CROP], [CROP, None], [Some((0.0, 0.0, f64::NAN, 792.0)), CROP], [CROP, Some((0.0, 0.0, 50.0, 792.0))]] {
        let result = run(crops, FRAGMENT, NEXT, 98.0, 700.0, 686.0, 55.0, false, None);
        assert_eq!(result[1][0], "abandon", "{result:?}");
    }
    for (fragment, next, first_y, fragment_y, following_y, fragment_x, intermediate) in [
        ("Ordinary discussion of results.", NEXT, 98.0, 700.0, 686.0, 55.0, false),
        (FRAGMENT, "5. Lane, D. Synthetic title. Journal 4, 70-80 (2023).", 98.0, 700.0, 686.0, 55.0, false),
        (FRAGMENT, "4. Ordinary text.", 98.0, 700.0, 686.0, 55.0, false),
        (FRAGMENT, NEXT, 400.0, 700.0, 686.0, 55.0, false),
        (FRAGMENT, NEXT, 98.0, 400.0, 386.0, 55.0, false),
        (FRAGMENT, NEXT, 98.0, 700.0, 640.0, 55.0, false),
        (FRAGMENT, NEXT, 98.0, 700.0, 686.0, 120.0, false),
        (FRAGMENT, NEXT, 98.0, 700.0, 686.0, 55.0, true),
    ] {
        let result = run([CROP, CROP], fragment, next, first_y, fragment_y, following_y, fragment_x, intermediate, None);
        assert_eq!(result[1][0], "abandon", "{result:?}");
    }
}

#[test]
fn indistinguishable_publication_like_body_is_also_quarantined() {
    let result = run([CROP, CROP], "Ordinary discussion cites Journal 3, 50-60 (2022).", NEXT, 98.0, 700.0, 686.0, 55.0, false, None);
    assert_eq!(result[1][0], "bibliography_unverified");
}

#[test]
fn preceding_body_or_title_prevents_recognition() {
    for label in ["title", "plain text", "abandon"] {
        let result = run([CROP, CROP], FRAGMENT, NEXT, 98.0, 700.0, 686.0, 55.0, false, Some(label));
        assert_eq!(result[0][0], "bibliography");
        assert_eq!(result[1][1], "abandon");
    }
}

#[test]
fn explicit_page_header_above_continuation_does_not_block_recognition() {
    for label in ["header", "page_header", "page_header_hybrid"] {
        let result = run([CROP, CROP], FRAGMENT, NEXT, 98.0, 700.0, 686.0, 55.0, false, Some(label));
        assert_eq!(result[0][0], "bibliography_unverified", "{result:?}");
        assert_eq!(result[1][0], label);
        assert_eq!(result[1][1], "bibliography_unverified");
        assert_eq!(result[1][3], "abandon");
    }
}

#[test]
fn header_requires_top_position_and_matching_layout() {
    for label in ["low_header", "unmatched_header"] {
        let result = run([CROP, CROP], FRAGMENT, NEXT, 98.0, 700.0, 686.0, 55.0, false, Some(label));
        assert_eq!(result[0][0], "bibliography", "{result:?}");
        assert_eq!(result[1][1], "abandon", "{result:?}");
    }
}

#[test]
fn layout_debug_paragraphs_preceding_real_content_do_not_block_detection() {
    let result = run([CROP, CROP], FRAGMENT, NEXT, 98.0, 700.0, 686.0, 55.0, false, Some("debug"));
    assert_eq!(result[0][0], "bibliography_unverified");
    assert_eq!(result[1][7], "bibliography_unverified");
    assert_eq!(result[1][8], "bibliography");
    assert_eq!(result[1][9], "abandon");
}

#[test]
fn header_crop_layout_and_paragraph_box_adversarial_cases() {
    for crop in [None, Some((0.0, 0.0, f64::NAN, 792.0)), Some((0.0, 0.0, 612.0, 700.0))] {
        let result = run([CROP, crop], FRAGMENT, NEXT, 98.0, 700.0, 686.0, 55.0, false, Some("header"));
        assert_eq!(result[1][1], "abandon", "{result:?}");
    }
    for label in ["missing_box", "nan_box", "tall_header", "below_threshold", "wrong_layout", "outside_layout", "nan_layout", "wrong_id"] {
        let result = run([CROP, CROP], FRAGMENT, NEXT, 98.0, 700.0, 686.0, 55.0, false, Some(label));
        assert_eq!(result[0][0], "bibliography", "{label}: {result:?}");
        assert_eq!(result[1][1], "abandon", "{label}: {result:?}");
    }
}

#[test]
fn header_threshold_and_debug_order_are_conservative() {
    let result = run([CROP, CROP], FRAGMENT, NEXT, 98.0, 700.0, 686.0, 55.0, false, Some("threshold_header"));
    assert_eq!(result[1][1], "bibliography_unverified", "{result:?}");
    let result = run([CROP, CROP], FRAGMENT, NEXT, 98.0, 700.0, 686.0, 55.0, false, Some("debug_header"));
    assert_eq!(result[1][2], "bibliography_unverified", "{result:?}");
    for label in ["header_debug", "two_headers"] {
        let result = run([CROP, CROP], FRAGMENT, NEXT, 98.0, 700.0, 686.0, 55.0, false, Some(label));
        assert_eq!(result[0][0], "bibliography", "{label}: {result:?}");
        assert_eq!(result[1][2], "abandon", "{label}: {result:?}");
    }
}
