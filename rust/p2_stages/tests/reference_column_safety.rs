use babeldoc_ir_core as ir;
use babeldoc_p2_stages::stages::paragraph_finder;
use babeldoc_p2_stages::stages::paragraph_finder_inputs::{FontFace, FontFamily, FontMapper, ParagraphFinderConfig, ParagraphFinderInputs, PrimaryFontFamily, RandomDebugIdSource};
use babeldoc_p2_stages::{NoopCancellation, NoopProgress, StageContext};

fn bounds(x: f64, y: f64, x2: f64, y2: f64) -> ir::FieldValue<ir::types::Box> {
    ir::BoxInit { x: Some(x), y: Some(y), x2: Some(x2), y2: Some(y2) }.into_value()
}

fn run_layout(lines: &[(i64, f64, f64, &str)]) -> Vec<Vec<(String, String, Option<i64>)>> {
    let root = ir::Node::new(ir::NodeData::Document(ir::DataDocument {
        page: vec![ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Page(Default::default()))))],
        total_pages: Some(1),
    }));
    let mut document = ir::Document::from_parts(root, Default::default(), Default::default()).unwrap();
    {
        let mut view = document.view::<ir::LayoutParserView>();
        let page = view.document().page_at(&view, 0).unwrap();
        let has_title = lines.iter().any(|line| line.0 == 3);
        let has_same_column_fragments = lines.iter().any(|line| line.0 == 4 || line.0 == 5);
        let mut layouts = vec![
            ir::PageLayoutInit { id: Some(1), class_name: Some("plain text".into()), r#box: Some(bounds(19.0, if has_same_column_fragments { 674.0 } else { 0.0 }, 300.0, if has_title && !has_same_column_fragments { 710.0 } else { 800.0 })), ..Default::default() }.into_value(),
            ir::PageLayoutInit { id: Some(2), class_name: Some("plain text".into()), r#box: Some(bounds(319.0, 0.0, 600.0, if has_title { 710.0 } else { 800.0 })), ..Default::default() }.into_value(),
        ];
        if has_title && !has_same_column_fragments {
            let title_x = lines.iter().find(|line| line.0 == 3).unwrap().1;
            layouts.push(ir::PageLayoutInit { id: Some(3), class_name: Some("title".into()), r#box: Some(bounds(title_x - 1.0, 710.0, title_x + 280.0, 800.0)), ..Default::default() }.into_value());
        }
        if has_same_column_fragments {
            let fragment_label = if has_title { "title" } else { "plain text" };
            layouts.push(ir::PageLayoutInit { id: Some(4), class_name: Some(fragment_label.into()), r#box: Some(bounds(19.0, 662.0, 300.0, 673.0)), ..Default::default() }.into_value());
            layouts.push(ir::PageLayoutInit { id: Some(5), class_name: Some("plain text".into()), r#box: Some(bounds(19.0, 640.0, 300.0, 661.0)), ..Default::default() }.into_value());
        }
        page.set_page_layout(&mut view, layouts).unwrap();
    }
    {
        let mut view = document.view::<ir::ParagraphFinderView>();
        let page = view.document().page_at(&view, 0).unwrap();
        let chars = lines.iter().flat_map(|(_, x, y, text)| text.chars().enumerate().map(move |(index, character)| {
            let left = x + index as f64 * 4.0;
            ir::PdfCharacterInit {
                char_unicode: Some(character.to_string()), pdf_character_id: Some(character as i64),
                r#box: Some(bounds(left, *y, left + 4.0, y + 8.0)),
                visual_bbox: Some(ir::VisualBboxInit { r#box: Some(bounds(left, *y, left + 4.0, y + 8.0)) }.into_value()),
                pdf_style: Some(ir::PdfStyleInit { font_id: Some("regular".into()), font_size: Some(10.0), ..Default::default() }.into_value()),
                ..Default::default()
            }.into_value()
        })).collect();
        page.set_pdf_character(&mut view, chars).unwrap();
    }
    let font_path = ["C:/Windows/Fonts/arial.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"].into_iter().find(|path| std::path::Path::new(path).exists()).unwrap();
    let font = FontFace::load("regular", font_path).unwrap();
    let mapper = FontMapper::new(FontFamily { base: vec![font], ..Default::default() }, PrimaryFontFamily::None).unwrap();
    let config = ParagraphFinderConfig { merge_alternating_line_numbers: Some(false), ..Default::default() };
    let mut ids = RandomDebugIdSource;
    let mut inputs = ParagraphFinderInputs { config: &config, font_mapper: &mapper, debug_ids: &mut ids };
    let mut context = StageContext::new(&NoopCancellation, &NoopProgress);
    paragraph_finder::process_with(&mut inputs, &mut document, &mut context).unwrap();
    let artifact = document.artifact().unwrap();
    artifact["document"]["page"].as_array().unwrap().iter().map(|page|
        page["pdf_paragraph"].as_array().unwrap().iter().map(|paragraph| (
            paragraph["unicode"].as_str().unwrap_or("").to_owned(),
            paragraph["layout_label"].as_str().unwrap_or("").to_owned(),
            paragraph["layout_id"].as_i64(),
        )).collect()).collect()
}

fn column_case(fragment: &str) -> Vec<Vec<(String, String, Option<i64>)>> {
    run_layout(&[
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. A fictional title "),
        (2, 320.0, 700.0, fragment),
        (2, 320.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
    ])
}

#[test]
fn column_publication_fragment_is_protected() {
    let result = column_case("continues here. Journal 3, 50-60 (2022). ");
    let fragment = result[0].iter().find(|entry| entry.0.contains("continues here")).unwrap();
    assert_eq!(fragment.1, "bibliography_unverified", "{result:?}");
}

#[test]
fn column_ordinary_text_before_next_reference_remains_translatable() {
    let result = column_case("ordinary body text discusses the 2022 results. ");
    let fragment = result[0].iter().find(|entry| entry.0.contains("ordinary body text")).unwrap();
    assert!(!matches!(fragment.1.as_str(), "bibliography" | "bibliography_unverified"), "{result:?}");
}

#[test]
fn column_body_with_reference_like_publication_data_requires_review() {
    let result = column_case("ordinary discussion cites Journal 3, 50-60 (2022). ");
    let fragment = result[0].iter().find(|entry| entry.0.contains("ordinary discussion")).unwrap();
    assert_eq!(fragment.1, "bibliography_unverified", "same publication evidence is ambiguous: {result:?}");
}

#[test]
fn complete_next_reference_is_separate_from_unfinished_previous_entry() {
    let result = run_layout(&[
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. A fictional title "),
        (2, 320.0, 700.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
    ]);
    let next = result[0].iter().find(|entry| entry.0.contains("4. Lane")).unwrap();
    assert_eq!(next.1, "bibliography", "{result:?}");
    assert!(!next.0.contains("fictional title"), "{result:?}");
}

#[test]
fn post_reference_new_section_closes_cross_column_context() {
    let result = run_layout(&[
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022)."),
        (3, 320.0, 724.0, "ACKNOWLEDGMENTS"),
        (2, 320.0, 688.0, "ordinary body text discusses Journal 4, 70-80 (2023)."),
        (2, 320.0, 676.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
    ]);
    let body = result[0].iter().find(|entry| entry.0.contains("ordinary body text")).unwrap();
    assert!(!matches!(body.1.as_str(), "bibliography" | "bibliography_unverified"), "new section should close reference context: {result:?}");
}

#[test]
fn publication_fragment_after_complete_entry_remains_translatable() {
    let result = run_layout(&[
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022)."),
        (2, 320.0, 700.0, "ordinary discussion cites Journal 3, 50-60 (2022). "),
        (2, 320.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
    ]);
    let fragment = result[0].iter().find(|entry| entry.0.contains("ordinary discussion")).unwrap();
    assert!(!matches!(fragment.1.as_str(), "bibliography" | "bibliography_unverified"), "{result:?}");
}

#[test]
fn reference_heading_does_not_confirm_ambiguous_column_fragment() {
    let result = run_layout(&[
        (3, 20.0, 724.0, "REFERENCES"),
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. A fictional title "),
        (2, 320.0, 700.0, "continues here. Journal 3, 50-60 (2022). "),
        (2, 320.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
    ]);
    let fragment = result[0].iter().find(|entry| entry.0.contains("continues here")).unwrap();
    assert_eq!(fragment.1, "bibliography_unverified", "{result:?}");
}

fn same_column_case(fragment: &str, title: bool) -> Vec<Vec<(String, String, Option<i64>)>> {
    let mut lines = vec![
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. A fictional title "),
    ];
    lines.push((if title { 3 } else { 4 }, 20.0, 664.0, fragment));
    lines.push((5, 20.0, 652.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."));
    run_layout(&lines)
}

#[test]
fn same_column_ordinary_body_after_unfinished_reference_remains_translatable() {
    let result = same_column_case("Ordinary discussion continues here.", false);
    let body = result[0].iter().find(|entry| entry.0.contains("Ordinary discussion")).unwrap();
    assert!(!matches!(body.1.as_str(), "bibliography" | "bibliography_unverified"), "{result:?}");
}

#[test]
fn same_column_reference_like_continuation_and_previous_require_review() {
    let result = same_column_case("continues here. Journal 3, 50-60 (2022).", false);
    for text in ["3. Reed", "continues here"] {
        let item = result[0].iter().find(|entry| entry.0.contains(text)).unwrap();
        assert_eq!(item.1, "bibliography_unverified", "{text}: {result:?}");
    }
}

#[test]
fn same_column_short_new_title_remains_translatable() {
    let result = same_column_case("APPENDIX", true);
    let title = result[0].iter().find(|entry| entry.0.contains("APPENDIX")).unwrap();
    assert!(!matches!(title.1.as_str(), "bibliography" | "bibliography_unverified"), "{result:?}");
}

#[test]
fn adjacent_column_reference_is_separated_from_following_body() {
    let result = run_layout(&[
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022)."),
        (2, 320.0, 700.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023). "),
        (2, 320.0, 688.0, "Ordinary explanatory text remains translatable."),
    ]);
    let reference = result[0].iter().find(|entry| entry.0.contains("4. Lane")).unwrap();
    let body = result[0].iter().find(|entry| entry.0.contains("Ordinary explanatory")).unwrap();
    assert_eq!(reference.1, "bibliography", "{result:?}");
    assert!(!reference.0.contains("Ordinary explanatory"), "{result:?}");
    assert!(!matches!(body.1.as_str(), "bibliography" | "bibliography_unverified"), "{result:?}");
}

#[test]
fn year_before_column_break_with_page_range_requires_review() {
    let result = run_layout(&[
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3 (2022), "),
        (2, 320.0, 700.0, "50-60. doi:10.1234/continuation. "),
        (2, 320.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
    ]);
    for text in ["3. Reed", "10.1234/continuation"] {
        let item = result[0].iter().find(|entry| entry.0.contains(text)).unwrap();
        assert_eq!(item.1, "bibliography_unverified", "{text}: {result:?}");
        assert!(!item.0.contains("4. Lane"), "{result:?}");
    }
}

#[test]
fn page_range_like_ordinary_body_requires_review_when_indistinguishable() {
    let result = run_layout(&[
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3 (2022), "),
        (2, 320.0, 700.0, "50-60. doi:10.1234/ordinary-discussion. "),
        (2, 320.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
    ]);
    let item = result[0].iter().find(|entry| entry.0.contains("ordinary-discussion")).unwrap();
    assert_eq!(item.1, "bibliography_unverified", "{result:?}");
}
