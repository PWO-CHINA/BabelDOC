#![cfg(feature = "reference-test-hooks")]

use babeldoc_ir_core as ir;
use babeldoc_p2_stages::stages::paragraph_finder::test_cross_page_fragments;
use babeldoc_p2_stages::stages::paragraph_finder_inputs::RandomDebugIdSource;

fn bounds(x: f64, y: f64, x2: f64, y2: f64) -> ir::FieldValue<ir::types::Box> {
    ir::BoxInit { x: Some(x), y: Some(y), x2: Some(x2), y2: Some(y2) }.into_value()
}

fn line(text: &str, y: f64, invalid_character: bool) -> ir::FieldValue<ir::types::PdfParagraphComposition> {
    let characters = text.chars().enumerate().map(|(index, character)| {
        let x = 20.0 + index as f64 * 5.0;
        let bottom = if invalid_character && index == 0 { f64::NAN } else { y };
        ir::PdfCharacterInit {
            char_unicode: Some(character.to_string()),
            r#box: Some(bounds(x, bottom, x + 5.0, y + 8.0)),
            visual_bbox: Some(ir::VisualBboxInit { r#box: Some(bounds(x, bottom, x + 5.0, y + 8.0)) }.into_value()),
            ..Default::default()
        }.into_value()
    }).collect();
    ir::PdfParagraphCompositionInit { pdf_line: Some(ir::PdfLineInit {
        pdf_character: characters, r#box: Some(bounds(20.0, y, 500.0, y + 8.0)), ..Default::default()
    }.into_value()), ..Default::default() }.into_value()
}

fn document(first_crop: Option<(f64, f64, f64, f64)>, second_crop: Option<(f64, f64, f64, f64)>, first_y: f64, second_y: f64, invalid_character: bool) -> ir::Document {
    let crop = |value: Option<(f64, f64, f64, f64)>| value.map(|(x, y, x2, y2)|
        ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Cropbox(ir::DataCropbox {
            r#box: Some(ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Box(ir::DataBox {
                x: Some(x), y: Some(y), x2: Some(x2), y2: Some(y2)
            })))))
        })))));
    let pages = [first_crop, second_crop].into_iter().map(|value| ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Page(ir::DataPage {
        cropbox: crop(value), ..Default::default()
    }))))).collect();
    let root = ir::Node::new(ir::NodeData::Document(ir::DataDocument { page: pages, total_pages: Some(2) }));
    let mut document = ir::Document::from_parts(root, Default::default(), Default::default()).unwrap();
    let mut view = document.view::<ir::ParagraphFinderView>();
    let first = view.document().page_at(&view, 0).unwrap();
    first.set_pdf_paragraph(&mut view, vec![ir::PdfParagraphInit {
        layout_label: Some("bibliography".into()), r#box: Some(bounds(20.0, first_y, 500.0, first_y + 8.0)),
        pdf_paragraph_composition: vec![line("3. Reed, C. An unfinished title", first_y, false)], ..Default::default()
    }.into_value()]).unwrap();
    let second = view.document().page_at(&view, 1).unwrap();
    second.set_pdf_paragraph(&mut view, vec![ir::PdfParagraphInit {
        layout_label: Some("plain text".into()), r#box: Some(bounds(20.0, second_y - 12.0, 500.0, second_y + 8.0)),
        pdf_paragraph_composition: vec![line("continued. Journal 3, 50-60 (2022). ", second_y, false),
            line("4. Lane, D. Synthetic title. Journal 4, 70-80 (2023).", second_y - 12.0, invalid_character)],
        ..Default::default()
    }.into_value()]).unwrap();
    drop(view);
    document
}

fn labels(mut document: ir::Document) -> (String, String, usize) {
    test_cross_page_fragments(&mut document, 2, &mut RandomDebugIdSource).unwrap();
    let artifact = document.artifact().unwrap();
    let pages = artifact["document"]["page"].as_array().unwrap();
    let first = &pages[0]["pdf_paragraph"][0];
    let second = pages[1]["pdf_paragraph"].as_array().unwrap();
    (first["layout_label"].as_str().unwrap().into(), second[0]["layout_label"].as_str().unwrap().into(), second.len())
}

#[test]
fn merged_numbered_fragment_is_quarantined_without_splitting() {
    assert_eq!(labels(document(None, None, 96.0, 700.0, false)), ("bibliography_unverified".into(), "bibliography_unverified".into(), 1));
}

#[test]
fn valid_crop_edge_refutation_and_invalid_character_prevent_quarantine() {
    let crop = Some((0.0, 0.0, 1000.0, 800.0));
    for document in [document(crop, None, 400.0, 700.0, false), document(None, crop, 96.0, 400.0, false), document(None, None, 96.0, 700.0, true)] {
        assert_eq!(labels(document), ("bibliography".into(), "plain text".into(), 1));
    }
}
