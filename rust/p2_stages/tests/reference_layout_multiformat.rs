use babeldoc_ir_core as ir;
use babeldoc_p2_stages::stages::paragraph_finder;
use babeldoc_p2_stages::stages::paragraph_finder_inputs::{FontFace, FontFamily, FontMapper, ParagraphFinderConfig, ParagraphFinderInputs, PrimaryFontFamily, RandomDebugIdSource};
use babeldoc_p2_stages::{NoopCancellation, NoopProgress, StageContext};

fn bounds(x: f64, y: f64, x2: f64, y2: f64) -> ir::FieldValue<ir::types::Box> {
    ir::BoxInit { x: Some(x), y: Some(y), x2: Some(x2), y2: Some(y2) }.into_value()
}

fn run(pages: &[Vec<(i64, f64, f64, &str)>]) -> Vec<Vec<(String, String, Option<i64>)>> {
    run_with_crop(pages, None)
}

fn run_with_crop(pages: &[Vec<(i64, f64, f64, &str)>], crop: Option<(f64, f64, f64, f64)>) -> Vec<Vec<(String, String, Option<i64>)>> {
    run_with_crops(pages, &vec![crop; pages.len()])
}

fn run_with_crops(pages: &[Vec<(i64, f64, f64, &str)>], crops: &[Option<(f64, f64, f64, f64)>]) -> Vec<Vec<(String, String, Option<i64>)>> {
    let root = ir::Node::new(ir::NodeData::Document(ir::DataDocument {
        page: pages.iter().enumerate().map(|(index, _)| ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Page(ir::DataPage {
            cropbox: crops[index].map(|(x, y, x2, y2)| ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Cropbox(ir::DataCropbox {
                r#box: Some(ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Box(ir::DataBox { x: Some(x), y: Some(y), x2: Some(x2), y2: Some(y2) }))))),
            }))))),
            ..Default::default()
        }))))).collect(),
        total_pages: Some(pages.len() as i64),
    }));
    let mut document = ir::Document::from_parts(root, Default::default(), Default::default()).unwrap();
    for (page_index, lines) in pages.iter().enumerate() {
        {
            let mut view = document.view::<ir::LayoutParserView>();
            let page = view.document().page_at(&view, page_index).unwrap();
            let layouts = lines.iter().map(|line| line.0).collect::<std::collections::BTreeSet<_>>().into_iter().map(|id| {
                let min_x = lines.iter().filter(|line| line.0 == id).map(|line| line.1).fold(f64::INFINITY, f64::min);
                let heading = lines.iter().filter(|line| line.0 == id).all(|line| matches!(line.3, "REFERENCES" | "REFERENCES AND NOTES" | "Bibliography" | "Appendix A"));
                ir::PageLayoutInit { id: Some(id), class_name: Some(if heading { "title" } else { "plain text" }.into()), r#box: Some(bounds(min_x - 1.0, -1000.0, min_x + 500.0, 2000.0)), ..Default::default() }.into_value()
            }).collect();
            page.set_page_layout(&mut view, layouts).unwrap();
        }
        {
            let mut view = document.view::<ir::ParagraphFinderView>();
            let page = view.document().page_at(&view, page_index).unwrap();
            let chars = lines.iter().flat_map(|(_, x, y, text)| text.chars().enumerate().map(move |(index, character)| {
                let left = x + index as f64 * 5.0;
                ir::PdfCharacterInit {
                    char_unicode: Some(character.to_string()), pdf_character_id: Some(character as i64),
                    r#box: Some(bounds(left, *y, left + 5.0, y + 8.0)),
                    visual_bbox: Some(ir::VisualBboxInit { r#box: Some(bounds(left, *y, left + 5.0, y + 8.0)) }.into_value()),
                    pdf_style: Some(ir::PdfStyleInit { font_id: Some("regular".into()), font_size: Some(10.0), ..Default::default() }.into_value()),
                    ..Default::default()
                }.into_value()
            })).collect();
            page.set_pdf_character(&mut view, chars).unwrap();
        }
    }
    let font_path = ["C:/Windows/Fonts/arial.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"].into_iter().find(|path| std::path::Path::new(path).exists()).expect("fixture requires a local font");
    let font = FontFace::load("regular", font_path).unwrap();
    let mapper = FontMapper::new(FontFamily { base: vec![font], ..Default::default() }, PrimaryFontFamily::None).unwrap();
    let config = ParagraphFinderConfig { merge_alternating_line_numbers: Some(false), ..Default::default() };
    let mut ids = RandomDebugIdSource;
    let mut inputs = ParagraphFinderInputs { config: &config, font_mapper: &mapper, debug_ids: &mut ids };
    let mut context = StageContext::new(&NoopCancellation, &NoopProgress);
    paragraph_finder::process_with(&mut inputs, &mut document, &mut context).unwrap();
    let artifact = document.artifact().unwrap();
    artifact["document"]["page"].as_array().unwrap().iter().map(|page| {
        page["pdf_paragraph"].as_array().unwrap().iter().map(|paragraph| (
            paragraph["unicode"].as_str().unwrap_or("").to_owned(),
            paragraph["layout_label"].as_str().unwrap_or("").to_owned(),
            paragraph["layout_id"].as_i64(),
        )).collect()
    }).collect()
}

fn numbered_references(count: usize) {
    let entries = ["1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). ", "2. Moss, B. Invented title. Journal 2, 30-40 (2021). ", "3. Reed, C. Fictional title. Journal 3, 50-60 (2022)."];
    let lines: Vec<_> = entries[..count].iter().enumerate().map(|(index, entry)| (1, 20.0, 700.0 - 12.0 * index as f64, *entry)).collect();
    let result = run(&[lines]);
    if count < 3 {
        assert_eq!(result[0].len(), 1, "{result:?}");
        assert_ne!(result[0][0].1, "bibliography", "{result:?}");
        for entry in &entries[..count] { assert!(result[0][0].0.contains(entry.trim()), "{result:?}"); }
    } else {
        assert_eq!(result[0].len(), count, "{result:?}");
        assert!(result[0].iter().all(|entry| entry.1 == "bibliography"), "{result:?}");
    }
}

#[test]
fn one_numbered_reference() { numbered_references(1); }

#[test]
fn two_numbered_references() { numbered_references(2); }

#[test]
fn three_numbered_references() { numbered_references(3); }

#[test]
fn ordinary_numbered_and_author_year_prose_remain_text() {
    for line in ["1. Open the file. 2. Select the language. 3. Start the task.", "Smith, A. (2020). explained the procedure in ordinary prose."] {
        let result = run(&[vec![(1, 20.0, 700.0, line)]]);
        assert!(result[0].iter().all(|entry| entry.1 != "bibliography"), "{result:?}");
        assert!(result[0].iter().map(|entry| entry.0.as_str()).collect::<String>().contains(line.trim()));
    }
}

#[test]
fn misaligned_reference_candidates_preserve_all_text() {
    let first = "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). ";
    let second = "2. Moss, B. Invented title. Journal 2, 30-40 (2021). ";
    let third = "3. Reed, C. Fictional title. Journal 3, 50-60 (2022).";
    let result = run(&[vec![(1, 20.0, 700.0, first), (1, 30.0, 688.0, second), (1, 20.0, 676.0, third)]]);
    let text = result[0].iter().map(|entry| entry.0.as_str()).collect::<String>();
    for marker in ["1.", "2.", "3.", "Imaginary title", "Invented title", "Fictional title"] { assert!(text.contains(marker), "{result:?}"); }
    assert_eq!(result[0].len(), 1, "misaligned candidates should not be split: {result:?}");
}

#[test]
fn continuation_across_pages_is_not_lost_or_attached_to_next_reference() {
    let result = run(&[
        vec![(1, 20.0, 700.0, "1. Vale, A. An imaginary title that ")],
        vec![(1, 20.0, 700.0, "continues here. Journal 1, 10-20 (2020). "), (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021).")],
    ]);
    let first = result[0].iter().map(|entry| entry.0.as_str()).collect::<String>();
    let second = result[1].iter().map(|entry| entry.0.as_str()).collect::<String>();
    assert!(first.contains("imaginary title"));
    assert!(second.contains("continues here") && second.contains("2. Moss"));
    assert!(!first.contains("2. Moss"));
    assert!(result[1].iter().all(|entry| entry.1 != "bibliography"), "insufficient local evidence must fall back: {result:?}");
}

#[test]
fn unfinished_numbered_reference_without_page_bounds_requires_review() {
    let result = run(&[
        vec![
            (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
            (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
            (1, 20.0, 676.0, "3. Reed, C. An unfinished reference title"),
        ],
        vec![
            (1, 20.0, 700.0, "continued. Journal 3, 50-60 (2022)."),
            (2, 20.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        ],
    ]);
    let fragment = result[1].iter().find(|item| item.0.contains("continued.")).expect("missing fragment");
    assert_eq!(fragment.1, "bibliography_unverified", "{result:?}");
}

#[test]
fn prose_prefix_is_retained_outside_bibliography() {
    let result = run(&[vec![
        (1, 20.0, 700.0, "A preceding discussion remains ordinary text. "),
        (1, 20.0, 688.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 676.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 664.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022)."),
    ]]);
    assert_eq!(result[0].len(), 4, "{result:?}");
    assert!(result[0][0].0.contains("preceding discussion"));
    assert_ne!(result[0][0].1, "bibliography");
    assert!(result[0][1..].iter().all(|entry| entry.1 == "bibliography"), "{result:?}");
}

#[test]
fn overlapping_glyph_boxes_still_indicate_distinct_lines() {
    let result = run(&[vec![
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 695.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 690.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022)."),
    ]]);
    assert_eq!(result[0].len(), 3, "{result:?}");
    assert!(result[0].iter().all(|entry| entry.1 == "bibliography"), "{result:?}");
}

#[test]
fn eight_unit_alignment_boundary() {
    for (offset, expected) in [(8.0, true), (9.0, false)] {
        let result = run(&[vec![
            (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
            (1, 20.0 + offset, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
            (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022)."),
        ]]);
        assert_eq!(result[0].iter().any(|entry| entry.1 == "bibliography"), expected, "offset {offset}: {result:?}");
    }
}

#[test]
fn nonconsecutive_and_insufficient_evidence_are_not_bibliography() {
    let cases = [
        ["1. Vale, A. Imaginary work (2020). ", "3. Moss, B. Invented work (2021). ", "4. Reed, C. Fictional work (2022)."],
        ["1. First action occurred in 2020. ", "2. Second action occurred in 2021. ", "3. Third action occurred in 2022."],
        ["1. Vale, A. Imaginary work (2020). ", "2. Moss, B. Invented work without year. ", "3. Reed, C. Fictional work without year."],
    ];
    for entries in cases {
        let lines = entries.iter().enumerate().map(|(index, entry)| (1, 20.0, 700.0 - index as f64 * 12.0, *entry)).collect();
        let result = run(&[lines]);
        assert!(result[0].iter().all(|entry| entry.1 != "bibliography"), "{result:?}");
        let text = result[0].iter().map(|entry| entry.0.as_str()).collect::<String>();
        for entry in entries { assert!(text.contains(entry.trim()), "{result:?}"); }
    }
}

#[test]
fn inline_numbers_are_not_reference_line_starts() {
    let result = run(&[vec![(1, 20.0, 700.0, "1. Vale, A. Sample (2020). 2. Moss, B. Sample (2021). 3. Reed, C. Sample (2022).")]]);
    assert_eq!(result[0].len(), 1, "{result:?}");
    assert_ne!(result[0][0].1, "bibliography", "{result:?}");
}

#[test]
fn exactly_half_of_four_entries_have_year_and_author() {
    let lines = vec![
        (1, 20.0, 700.0, "1. Vale, A. Imaginary work (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented work (2021). "),
        (1, 20.0, 676.0, "3. Supplementary material. "),
        (1, 20.0, 664.0, "4. Additional material."),
    ];
    let result = run(&[lines]);
    assert_eq!(result[0].len(), 4, "{result:?}");
    assert!(result[0].iter().all(|entry| entry.1 == "bibliography"), "{result:?}");
}

#[test]
fn indented_references_following_outdented_body_are_protected() {
    let result = run(&[vec![
        (1, 10.0, 700.0, "A preceding ordinary paragraph. "),
        (1, 20.0, 688.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 676.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 664.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022)."),
    ]]);
    let paragraphs = &result[0];
    assert_eq!(paragraphs.len(), 4, "{result:?}");
    assert!(paragraphs[0].0.contains("preceding ordinary paragraph"));
    assert_ne!(paragraphs[0].1, "bibliography", "{result:?}");
    for (index, number) in [1, 2, 3].iter().enumerate() {
        assert!(paragraphs[index + 1].0.starts_with(&format!("{number}.")), "{result:?}");
        assert_eq!(paragraphs[index + 1].1, "bibliography", "{result:?}");
    }
}

#[test]
fn unrelated_year_like_line_does_not_absorb_references_or_get_protected() {
    let lines = [
        "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). ",
        "2. Moss, B. Invented title. Journal 2, 30-40 (2021). ",
        "2020. An unrelated numbered line. ",
        "3. Reed, C. Fictional title. Journal 3, 50-60 (2022).",
    ];
    let result = run(&[lines.iter().enumerate().map(|(index, text)| (1, 20.0, 700.0 - index as f64 * 12.0, *text)).collect()]);
    let combined = result[0].iter().map(|entry| entry.0.as_str()).collect::<String>();
    for line in lines { assert_eq!(combined.matches(line.trim()).count(), 1, "{result:?}"); }
    assert!(result[0].iter().all(|entry| !entry.0.contains("unrelated numbered line") || entry.1 != "bibliography"), "{result:?}");
    let protected = result[0].iter().filter(|entry| entry.1 == "bibliography").count();
    assert!(protected == 0 || protected == 3, "partial or unsafe recognition: {result:?}");
}

#[test]
fn two_author_year_prose_lines_are_not_bibliography() {
    let lines = ["Smith, A. (2020). explained the procedure in ordinary prose. ", "Jones, B. (2021). reported the result in ordinary prose."];
    let result = run(&[lines.iter().enumerate().map(|(index, text)| (1, 20.0, 700.0 - index as f64 * 12.0, *text)).collect()]);
    assert!(result[0].iter().all(|entry| entry.1 != "bibliography"), "{result:?}");
    let combined = result[0].iter().map(|entry| entry.0.as_str()).collect::<String>();
    for line in lines { assert_eq!(combined.matches(line.trim()).count(), 1, "{result:?}"); }
}

#[test]
fn next_number_in_separate_same_page_layout_is_protected() {
    let lines = vec![
        (1, 20.0, 700.0, "36. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "37. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "38. Reed, C. Fictional title. Journal 3, 50-60 (2022)."),
        (2, 700.0, 700.0, "39. Lane, D. Synthetic title. Journal 4, 70-80 (2023). doi:10.1234/test."),
    ];
    let result = run(&[lines]);
    for number in 36..=39 {
        let matching: Vec<_> = result[0].iter().filter(|entry| entry.0.starts_with(&format!("{number}."))).collect();
        assert_eq!(matching.len(), 1, "{result:?}");
        assert_eq!(matching[0].1, "bibliography", "{result:?}");
        assert_eq!(matching[0].2, Some(if number == 39 { 2 } else { 1 }), "layout mismatch: {result:?}");
    }
}

#[test]
fn isolated_ordinary_numbered_line_without_context_is_not_protected() {
    let result = run(&[vec![(1, 20.0, 700.0, "39. Complete the ordinary task and save the file.")]]);
    assert_eq!(result[0].len(), 1, "{result:?}");
    assert_ne!(result[0][0].1, "bibliography", "{result:?}");
    assert!(result[0][0].0.starts_with("39."));
}

#[test]
fn third_reference_keeps_its_complete_parenthesized_year() {
    let third = "3. Reed, C. Fictional title. Journal 3, 50-60 (2022).";
    let result = run(&[vec![
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, third),
    ]]);
    let matching: Vec<_> = result[0].iter().filter(|entry| entry.0.starts_with("3.")).collect();
    assert_eq!(matching.len(), 1, "{result:?}");
    assert_eq!(matching[0].0, third, "{result:?}");
    assert_eq!(matching[0].1, "bibliography", "{result:?}");
    assert_eq!(result[0].iter().map(|entry| entry.0.matches("(2022).").count()).sum::<usize>(), 1, "{result:?}");
}

#[test]
fn cross_column_continuation_and_body_are_not_lost_or_joined_to_next_entry() {
    let result = run(&[vec![
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. A fictional title "),
        (2, 700.0, 700.0, "continues across the column. Journal 3, 50-60 (2022). "),
        (2, 700.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        (3, 1400.0, 700.0, "Ordinary independent body text must remain translatable."),
    ]]);
    let paragraphs = &result[0];
    let all_text = paragraphs.iter().map(|entry| entry.0.as_str()).collect::<String>();
    for part in ["A fictional title", "continues across the column", "(2022).", "4. Lane", "Ordinary independent body text"] {
        assert_eq!(all_text.matches(part).count(), 1, "{result:?}");
    }
    let next = paragraphs.iter().find(|entry| entry.0.contains("4. Lane")).expect("missing next reference");
    assert!(!next.0.contains("continues across the column"), "continuation absorbed into next entry: {result:?}");
    assert_eq!(next.2, Some(2), "{result:?}");
    let body = paragraphs.iter().find(|entry| entry.0.contains("Ordinary independent body text")).expect("missing body");
    assert_ne!(body.1, "bibliography", "{result:?}");
    assert!(!body.0.contains("4. Lane") && !body.0.contains("continues across the column"), "body joined to reference: {result:?}");
    assert_eq!(body.2, Some(3), "{result:?}");
}

#[test]
fn ordinary_numbered_line_in_next_column_is_not_protected_by_context() {
    let result = run(&[vec![
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022)."),
        (2, 700.0, 700.0, "4. Complete the ordinary task and save the file."),
    ]]);
    let body = result[0].iter().find(|entry| entry.0.contains("Complete the ordinary task")).expect("missing body");
    assert_eq!(body.2, Some(2), "{result:?}");
    assert_ne!(body.1, "bibliography", "{result:?}");
    assert!(!body.0.contains("Fictional title"), "{result:?}");
}

fn check_distant_ordinary_number(layout: i64, x: f64, y: f64) {
        let result = run(&[vec![
            (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
            (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
            (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022)."),
            (layout, x, y, "4. Smith, A. explained the ordinary procedure in 2023."),
        ]]);
        let body = result[0].iter().find(|entry| entry.0.contains("ordinary procedure")).expect("missing body");
        assert_eq!(body.2, Some(layout), "{result:?}");
        assert_ne!(body.1, "bibliography", "distant ordinary text: {result:?}");
        assert!(!body.0.contains("Fictional title"), "{result:?}");
}

#[test]
fn distant_same_layout_ordinary_number_is_not_protected() { check_distant_ordinary_number(1, 20.0, 100.0); }

#[test]
fn distant_next_layout_ordinary_number_is_not_protected() { check_distant_ordinary_number(2, 700.0, 100.0); }

#[test]
fn wrapped_parenthesized_year_is_not_a_reference_number() {
    let result = run(&[vec![
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 ("),
        (1, 20.0, 688.0, "2020). "),
        (1, 20.0, 676.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 664.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022)."),
    ]]);
    let first = result[0].iter().find(|entry| entry.0.starts_with("1.")).expect("missing first entry");
    assert_eq!(first.1, "bibliography", "{result:?}");
    assert!(first.0.contains("2020)"), "year detached from first entry: {result:?}");
    assert!(result[0].iter().all(|entry| !entry.0.trim_start().starts_with("2020)")), "year treated as separate numbered paragraph: {result:?}");
    for number in 1..=3 {
        assert_eq!(result[0].iter().filter(|entry| entry.0.starts_with(&format!("{number}."))).count(), 1, "{result:?}");
    }
}

#[test]
fn year_before_column_break_does_not_leave_continuation_unprotected() {
    let result = run(&[vec![
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3 (2022), "),
        (2, 700.0, 700.0, "50-60. doi:10.1234/continuation. "),
        (2, 700.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
    ]]);
    let continuation = result[0].iter().find(|entry| entry.0.contains("10.1234/continuation")).expect("missing continuation");
    assert_eq!(continuation.1, "bibliography", "continuation is unprotected: {result:?}");
    assert!(!continuation.0.contains("4. Lane"), "continuation merged with next entry: {result:?}");
    assert_eq!(continuation.2, Some(2), "{result:?}");
    let next = result[0].iter().find(|entry| entry.0.contains("4. Lane")).expect("missing next entry");
    assert_eq!(next.1, "bibliography", "{result:?}");
    assert!(!next.0.contains("10.1234/continuation"), "{result:?}");
}

#[test]
fn ambiguous_page_top_continuation_is_not_mislabeled() {
    let result = run(&[
        vec![
            (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
            (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
            (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3 (2022), "),
        ],
        vec![
            (1, 20.0, 700.0, "50-60. doi:10.1234/continuation. "),
            (1, 20.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        ],
    ]);
    let continuation = result[1].iter().find(|entry| entry.0.contains("10.1234/continuation")).expect("missing continuation");
    assert_ne!(continuation.1, "bibliography", "ambiguous page-top text was mislabeled: {result:?}");
    assert!(!continuation.0.contains("4. Lane"), "continuation merged with next reference: {result:?}");
    let next = result[1].iter().find(|entry| entry.0.contains("4. Lane")).expect("missing next reference");
    assert_eq!(next.1, "bibliography", "{result:?}");
    assert!(!next.0.contains("10.1234/continuation"), "{result:?}");
}

#[test]
fn author_year_prose_with_volume_like_numbers_is_not_protected() {
    let lines = [
        "Smith, A. (2020). reported 12, 34-56 as ordinary measurement values. ",
        "Jones, B. (2021). recorded 15, 70-90 as ordinary measurement values.",
    ];
    let result = run(&[lines.iter().enumerate().map(|(index, text)| (1, 20.0, 700.0 - index as f64 * 12.0, *text)).collect()]);
    assert!(result[0].iter().all(|entry| entry.1 != "bibliography"), "ordinary prose marked bibliography: {result:?}");
    let combined = result[0].iter().map(|entry| entry.0.as_str()).collect::<String>();
    for line in lines {
        assert_eq!(combined.matches(line.trim()).count(), 1, "ordinary prose was lost or duplicated: {result:?}");
    }
}

#[test]
fn adjacent_single_reference_does_not_absorb_following_body() {
    let reference = "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023).";
    let body = "This ordinary explanatory paragraph must remain translatable.";
    let result = run(&[vec![
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022)."),
        (2, 700.0, 700.0, reference),
        (2, 700.0, 688.0, body),
    ]]);
    let reference_paragraph = result[0].iter().find(|entry| entry.0.contains(reference)).expect("missing reference");
    let body_paragraph = result[0].iter().find(|entry| entry.0.contains(body)).expect("missing body");
    assert_eq!(reference_paragraph.1, "bibliography", "{result:?}");
    assert!(!reference_paragraph.0.contains(body), "reference swallowed body: {result:?}");
    assert_ne!(body_paragraph.1, "bibliography", "body marked bibliography: {result:?}");
    assert!(!body_paragraph.0.contains(reference), "body joined to reference: {result:?}");
    let combined = result[0].iter().map(|entry| entry.0.as_str()).collect::<String>();
    assert_eq!(combined.matches(reference).count(), 1, "{result:?}");
    assert_eq!(combined.matches(body).count(), 1, "{result:?}");
}

#[test]
fn author_year_entries_require_a_preceding_reference_heading() {
    let entries = [
        (1, 20.0, 700.0, "Smith, A. (2020). An imaginary investigation. Journal of Synthetic Studies 12, 10-20. "),
        (1, 20.0, 688.0, "Jones, B. (2021). A second synthetic investigation. Journal of Synthetic Studies 13, 30-40."),
    ];
    let without_heading = run(&[entries.to_vec()]);
    assert!(without_heading[0].iter().all(|item| item.1 != "bibliography"));
    let with_heading = run(&[
        vec![(99, 20.0, 700.0, "REFERENCES")],
        entries.to_vec(),
    ]);
    let references: Vec<_> = with_heading[1].iter().filter(|item| item.1 == "bibliography").collect();
    assert_eq!(references.len(), 2, "{with_heading:?}");
    assert!(references[0].0.contains("Smith, A."));
    assert!(references[1].0.contains("Jones, B."));
}

#[test]
fn reference_heading_followed_by_unterminated_entry_continues_on_next_page() {
    let first = "Smith, A., Jones, B. and Reed, C. (2020). A synthetic title. Journal of Examples 12, 10-20";
    let second = "Moss, D. (2021). Another synthetic title. Journal of Examples 13, 30-40";
    let third = "Vale, E. (2022). A third synthetic title. Journal of Examples 14, 50-60";
    let result = run(&[
        vec![(99, 20.0, 700.0, "REFERENCES")],
        vec![(1, 20.0, 700.0, first)],
        vec![(1, 20.0, 700.0, second), (1, 20.0, 688.0, third)],
    ]);
    for (page_index, source) in [(1, first), (2, second), (2, third)] {
        let entry = result[page_index].iter().find(|item| item.0.contains(source)).expect("missing reference");
        assert!(matches!(entry.1.as_str(), "bibliography" | "bibliography_unverified"), "{result:?}");
    }
}

#[test]
fn wrapped_author_list_remains_one_reference() {
    let result = run(&[
        vec![(99, 20.0, 700.0, "REFERENCES")],
        vec![
            (1, 20.0, 700.0, "Smith, A., Jones, B., "),
            (1, 20.0, 688.0, "Reed, C. and Vale, D. (2020). A synthetic title. Journal of Examples 12, 10-20. "),
            (1, 20.0, 676.0, "Moss, E. (2021). Another synthetic title. Journal of Examples 13, 30-40."),
        ],
    ]);
    let entry = result[1].iter().find(|item| item.0.contains("Smith, A.")).expect("missing reference");
    assert!(matches!(entry.1.as_str(), "bibliography" | "bibliography_unverified"), "{result:?}");
    assert!(entry.0.contains("Reed, C."), "author list was split: {result:?}");
    assert!(!entry.0.contains("Moss, E."), "consecutive entries merged: {result:?}");
}

#[test]
fn wrapped_second_entry_author_group_is_not_split() {
    let result = run(&[
        vec![(99, 20.0, 700.0, "REFERENCES")],
        vec![
            (1, 20.0, 700.0, "Smith, A. (2020). An imaginary investigation. Journal of Synthetic Studies 12, 10-20. "),
            (1, 32.0, 688.0, "Jones, B., "),
            (1, 20.0, 676.0, "Reed, C. (2021). A second synthetic investigation. Journal of Synthetic Studies 13, 30-40. "),
            (1, 20.0, 664.0, "Moss, D. (2022). A third synthetic investigation. Journal of Synthetic Studies 14, 50-60."),
        ],
    ]);
    let jones = result[1].iter().find(|item| item.0.contains("Jones, B.")).expect("missing first author");
    let reed = result[1].iter().find(|item| item.0.contains("Reed, C.")).expect("missing second author");
    assert_eq!(jones, reed, "author group was split: {result:?}");
    assert_eq!(jones.1, "bibliography_unverified", "{result:?}");
    assert!(jones.0.contains("Smith, A.") && !jones.0.contains("Moss, D."), "{result:?}");
    for name in ["Smith, A.", "Jones, B.", "Reed, C.", "Moss, D."] {
        assert_eq!(result[1].iter().map(|item| item.0.matches(name).count()).sum::<usize>(), 1, "{result:?}");
    }
}

#[test]
fn ambiguous_author_group_does_not_disable_surrounding_references() {
    let result = run(&[
        vec![(99, 20.0, 700.0, "REFERENCES")],
        vec![
            (1, 20.0, 700.0, "Alder, A. (2020). First synthetic study. Journal of Examples 10, 1-2. "),
            (1, 20.0, 688.0, "Birch, B. (2020). Second synthetic study. Journal of Examples 11, 3-4. "),
            (1, 20.0, 676.0, "Cedar, C. (2020). Third synthetic study. Journal of Examples 12, 5-6. "),
            (1, 32.0, 664.0, "Dover, D., "),
            (1, 20.0, 652.0, "Eaton, E. (2020). Fourth synthetic study. Journal of Examples 13, 7-8. "),
            (1, 20.0, 640.0, "Forest, F. (2020). Fifth synthetic study. Journal of Examples 14, 9-10. "),
            (1, 20.0, 628.0, "Grove, G. (2020). Sixth synthetic study. Journal of Examples 15, 11-12. "),
            (1, 20.0, 616.0, "Holly, H. (2020). Seventh synthetic study. Journal of Examples 16, 13-14."),
        ],
    ]);
    let combined = result[1].iter().find(|item| item.0.contains("Dover, D.")).expect("missing author");
    assert_eq!(combined.1, "bibliography_unverified", "{result:?}");
    assert!(combined.0.contains("Cedar, C.") && combined.0.contains("Eaton, E."), "{result:?}");
    for name in ["Alder, A.", "Birch, B.", "Forest, F.", "Grove, G.", "Holly, H."] {
        let entry = result[1].iter().find(|item| item.0.contains(name)).expect("missing surrounding entry");
        assert_eq!(entry.1, "bibliography", "{name}: {result:?}");
    }
}

#[test]
fn multiple_ambiguous_author_groups_remain_locally_protected() {
    let result = run(&[
        vec![(99, 20.0, 700.0, "REFERENCES")],
        vec![
            (1, 20.0, 700.0, "Alder, A. (2020). First synthetic study. Journal of Examples 10, 1-2. "),
            (1, 32.0, 688.0, "Birch, B., "),
            (1, 20.0, 676.0, "Cedar, C. (2020). Second synthetic study. Journal of Examples 11, 3-4. "),
            (1, 32.0, 664.0, "Dover, D., "),
            (1, 32.0, 652.0, "Eaton, E., "),
            (1, 20.0, 640.0, "Forest, F. (2020). Third synthetic study. Journal of Examples 12, 5-6. "),
            (1, 20.0, 628.0, "Grove, G. (2020). Fourth synthetic study. Journal of Examples 13, 7-8. "),
            (1, 20.0, 616.0, "Holly, H. (2020). Fifth synthetic study. Journal of Examples 14, 9-10. "),
            (1, 20.0, 604.0, "Ivy, I. (2020). Sixth synthetic study. Journal of Examples 15, 11-12."),
        ],
    ]);
    let ambiguous = result[1].iter().find(|item| item.0.contains("Birch, B.")).expect("missing authors");
    assert_eq!(ambiguous.1, "bibliography_unverified", "{result:?}");
    for name in ["Alder, A.", "Birch, B.", "Cedar, C.", "Dover, D.", "Eaton, E.", "Forest, F."] {
        assert!(ambiguous.0.contains(name), "{name}: {result:?}");
        assert_eq!(result[1].iter().map(|item| item.0.matches(name).count()).sum::<usize>(), 1, "{result:?}");
    }
    for name in ["Grove, G.", "Holly, H.", "Ivy, I."] {
        let entry = result[1].iter().find(|item| item.0.contains(name)).expect("missing entry");
        assert_eq!(entry.1, "bibliography", "{name}: {result:?}");
    }
}

#[test]
fn misaligned_author_followed_by_multiple_aligned_authors_is_not_split() {
    let result = run(&[
        vec![(99, 20.0, 700.0, "REFERENCES")],
        vec![
            (1, 20.0, 700.0, "Alder, A. (2020). First synthetic study. Journal of Examples 10, 1-2. "),
            (1, 32.0, 688.0, "Birch, B., "),
            (1, 20.0, 676.0, "Cedar, C., "),
            (1, 20.0, 664.0, "Dover, D. (2020). Second synthetic study. Journal of Examples 11, 3-4. "),
            (1, 20.0, 652.0, "Eaton, E. (2020). Third synthetic study. Journal of Examples 12, 5-6. "),
            (1, 20.0, 640.0, "Forest, F. (2020). Fourth synthetic study. Journal of Examples 13, 7-8."),
        ],
    ]);
    let ambiguous = result[1].iter().find(|item| item.0.contains("Birch, B.")).expect("missing authors");
    assert_eq!(ambiguous.1, "bibliography_unverified", "{result:?}");
    for name in ["Cedar, C.", "Dover, D."] {
        assert!(ambiguous.0.contains(name), "author group split: {result:?}");
    }
    let next = result[1].iter().find(|item| item.0.contains("Eaton, E.")).expect("missing next entry");
    assert!(!next.0.contains("Dover, D."), "{result:?}");
}

#[test]
fn wrapped_author_like_body_without_reference_heading_remains_translatable() {
    let result = run(&[vec![
        (1, 20.0, 700.0, "Smith, A. (2020). An imaginary investigation. Journal of Synthetic Studies 12, 10-20. "),
        (1, 32.0, 688.0, "Jones, B., "),
        (1, 20.0, 676.0, "Reed, C. (2021). A second synthetic investigation. Journal of Synthetic Studies 13, 30-40."),
    ]]);
    assert!(result[0].iter().all(|item| !matches!(item.1.as_str(), "bibliography" | "bibliography_unverified")), "{result:?}");
}

#[test]
fn complete_author_year_entries_without_final_period_are_verified() {
    let entries = [
        "Smith, A. (2020). An imaginary investigation. Journal of Synthetic Studies 12, 10-20 ",
        "Jones, B. (2021). A second synthetic investigation. Journal of Synthetic Studies 13, 30-40",
    ];
    let lines = entries.iter().enumerate().map(|(index, entry)|
        (1, 20.0, 700.0 - 12.0 * index as f64, *entry)).collect();
    let result = run(&[vec![(99, 20.0, 700.0, "REFERENCES")], lines]);
    assert_eq!(result[1].len(), 2, "{result:?}");
    assert!(result[1].iter().all(|entry| entry.1 == "bibliography"), "{result:?}");
}

#[test]
fn author_year_entries_with_abbreviated_journals_are_verified() {
    let entries = [
        "Smith, A. (2020). An imaginary investigation. J. Synth. Stud. 12, 10-20. ",
        "Jones, B. (2021). A second synthetic investigation. Proc. Example Acad. 13, 30-40.",
    ];
    let lines = entries.iter().enumerate().map(|(index, entry)|
        (1, 20.0, 700.0 - 12.0 * index as f64, *entry)).collect();
    let result = run(&[vec![(99, 20.0, 700.0, "REFERENCES")], lines]);
    assert_eq!(result[1].len(), 2, "{result:?}");
    assert!(result[1].iter().all(|entry| entry.1 == "bibliography"), "{result:?}");
}

#[test]
fn incomplete_author_year_publication_details_remain_unverified() {
    let entries = [
        "Smith, A. (2020). An imaginary investigation. Journal of Synthetic Studies 12, 10 ",
        "Jones, B. (2021). A second synthetic investigation. Journal of Synthetic Studies 13, 30",
    ];
    let lines = entries.iter().enumerate().map(|(index, entry)|
        (1, 20.0, 700.0 - 12.0 * index as f64, *entry)).collect();
    let result = run(&[vec![(99, 20.0, 700.0, "REFERENCES")], lines]);
    assert_eq!(result[1].len(), 2, "{result:?}");
    assert!(result[1].iter().all(|entry| entry.1 == "bibliography_unverified"), "{result:?}");
}

#[test]
fn reference_section_preserves_unverified_author_year_candidate() {
    let entry = "Smith, A. (2020). A title with incomplete publication details.";
    let result = run(&[
        vec![(99, 20.0, 700.0, "REFERENCES")],
        vec![(1, 20.0, 700.0, entry)],
    ]);
    let candidate = result[1].iter().find(|item| item.0.contains(entry)).expect("missing entry");
    assert_eq!(candidate.1, "bibliography_unverified", "{result:?}");
    let ordinary = run(&[vec![(1, 20.0, 700.0, entry)]]);
    assert!(ordinary[0].iter().all(|item| item.1 != "bibliography_unverified"), "{ordinary:?}");
}

#[test]
fn unsupported_author_year_variants_remain_unprotected() {
    for entry in [
        "Smith, A (2020). A synthetic title. Example Journal 12, 10-20.",
        "Smith, Alice 2020. A synthetic title. Example Journal 12, 10-20.",
    ] {
        let with_heading = run(&[
            vec![(99, 20.0, 700.0, "REFERENCES")],
            vec![(1, 20.0, 700.0, entry)],
        ]);
        let candidate = with_heading[1].iter().find(|item| item.0.contains("Smith,")).expect("missing candidate");
        assert!(!matches!(candidate.1.as_str(), "bibliography" | "bibliography_unverified"), "{with_heading:?}");
        let without_heading = run(&[vec![(1, 20.0, 700.0, entry)]]);
        assert!(without_heading[0].iter().all(|item| item.1 != "bibliography_unverified"), "{without_heading:?}");
    }
    let prose = "Smith, A (2020) described an ordinary procedure.";
    let result = run(&[vec![(99, 20.0, 700.0, "REFERENCES")], vec![(1, 20.0, 700.0, prose)]]);
    assert!(result[1].iter().all(|item| item.1 != "bibliography_unverified"), "{result:?}");
    let malformed = "Smith, A (2020. A synthetic title. Example Journal 12, 10-20.";
    let result = run(&[vec![(99, 20.0, 700.0, "REFERENCES")], vec![(1, 20.0, 700.0, malformed)]]);
    assert!(result[1].iter().all(|item| item.1 != "bibliography_unverified"), "{result:?}");
}

#[test]
fn author_year_leading_whitespace_stays_with_first_candidate() {
    for prefix in ["  ", "\n  "] {
        let first = format!("{prefix}Smith, A. (2020). An imaginary investigation. Journal of Synthetic Studies 12, 10-20. ");
        let second = "Jones, B. (2021). A second synthetic investigation. Journal of Synthetic Studies 13, 30-40.";
        let result = run(&[
            vec![(99, 20.0, 700.0, "REFERENCES")],
            vec![(1, 20.0, 700.0, &first), (1, 20.0, 688.0, second)],
        ]);
        assert_eq!(result[1].len(), 2, "{result:?}");
        assert!(result[1][0].0.contains("Smith, A."), "{result:?}");
        assert_eq!(result[1][0].1, "bibliography", "{result:?}");
        assert_eq!(result[1][1].1, "bibliography", "{result:?}");
    }
}

#[test]
fn unverified_author_year_leading_whitespace_stays_protected() {
    for prefix in ["  ", "\n  "] {
        let entry = format!("{prefix}Smith, A. (2020). A title with incomplete publication details.");
        let result = run(&[
            vec![(99, 20.0, 700.0, "REFERENCES")],
            vec![(1, 20.0, 700.0, &entry)],
        ]);
        assert_eq!(result[1].len(), 1, "{result:?}");
        assert_eq!(result[1][0].1, "bibliography_unverified", "{result:?}");
        assert!(result[1][0].0.contains("Smith, A."), "{result:?}");
    }
}

#[test]
fn mixed_author_year_candidates_preserve_unverified_entry() {
    let result = run(&[
        vec![(99, 20.0, 700.0, "REFERENCES")],
        vec![
            (1, 20.0, 700.0, "Smith, A. (2020). An imaginary investigation. Journal of Synthetic Studies 12, 10-20. "),
            (1, 20.0, 688.0, "Jones, B. (2021). A second synthetic investigation. Journal of Synthetic Studies 13, 30-40. "),
            (1, 20.0, 676.0, "Moss, C. (2022). A third synthetic investigation. Journal of Synthetic Studies 14, 50-60. "),
            (1, 20.0, 664.0, "Reed, D. (2023). A work with incomplete publication details."),
        ],
    ]);
    assert_eq!(result[1].iter().filter(|item| item.1 == "bibliography").count(), 3, "{result:?}");
    let unverified = result[1].iter().find(|item| item.0.contains("Reed, D.")).expect("missing entry");
    assert_eq!(unverified.1, "bibliography_unverified", "{result:?}");
}

#[test]
fn reference_section_preserves_insufficient_author_year_candidates() {
    for entries in [
        vec![
            "Smith, A. (2020). A title without complete publication details. ",
            "Jones, B. (2021). Another title without complete publication details.",
        ],
        vec![
            "Smith, A. (2020). An imaginary investigation. Journal of Synthetic Studies 12, 10-20. ",
            "Jones, B. (2021). A title without complete publication details. ",
            "Moss, C. (2022). Another title without complete publication details.",
        ],
    ] {
        let lines = entries.iter().enumerate().map(|(index, entry)|
            (1, 20.0, 700.0 - 12.0 * index as f64, *entry)).collect();
        let result = run(&[vec![(99, 20.0, 700.0, "REFERENCES")], lines]);
        for entry in &entries {
            let name = entry.split(',').next().unwrap();
            let candidate = result[1].iter().find(|item| item.0.contains(name)).expect("missing candidate");
            assert_eq!(candidate.1, "bibliography_unverified", "{result:?}");
        }
        let ordinary_lines = entries.iter().enumerate().map(|(index, entry)|
            (1, 20.0, 700.0 - 12.0 * index as f64, *entry)).collect();
        let without_heading = run(&[ordinary_lines]);
        assert!(without_heading[0].iter().all(|item| item.1 != "bibliography_unverified"), "{without_heading:?}");
    }
}

#[test]
fn new_section_closes_author_year_reference_context() {
    let result = run(&[
        vec![(99, 20.0, 700.0, "REFERENCES")],
        vec![(98, 20.0, 700.0, "Appendix A")],
        vec![
            (1, 20.0, 700.0, "Smith, A. (2020). An imaginary investigation. Journal of Synthetic Studies 12, 10-20. "),
            (1, 20.0, 688.0, "Jones, B. (2021). A second synthetic investigation. Journal of Synthetic Studies 13, 30-40."),
        ],
    ]);
    assert!(result[2].iter().all(|item| item.1 != "bibliography"), "{result:?}");
}
