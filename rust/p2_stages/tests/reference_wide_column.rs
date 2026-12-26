mod fixture {
    use babeldoc_ir_core as ir;
    use babeldoc_p2_stages::stages::paragraph_finder;
    use babeldoc_p2_stages::stages::paragraph_finder_inputs::{FontFace, FontFamily, FontMapper, ParagraphFinderConfig, ParagraphFinderInputs, PrimaryFontFamily, RandomDebugIdSource};
    use babeldoc_p2_stages::{NoopCancellation, NoopProgress, StageContext};

    fn bounds(x: f64, y: f64, x2: f64, y2: f64) -> ir::FieldValue<ir::types::Box> {
        ir::BoxInit { x: Some(x), y: Some(y), x2: Some(x2), y2: Some(y2) }.into_value()
    }

    pub fn run_precise(pages: &[Vec<(i64, f64, f64, &str)>], crop: Option<(f64, f64, f64, f64)>) -> Vec<Vec<(String, String, Option<i64>)>> {
        let root = ir::Node::new(ir::NodeData::Document(ir::DataDocument {
            page: pages.iter().map(|_| ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Page(ir::DataPage {
                cropbox: crop.map(|(x, y, x2, y2)| ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Cropbox(ir::DataCropbox {
                    r#box: Some(ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Box(ir::DataBox { x: Some(x), y: Some(y), x2: Some(x2), y2: Some(y2) }))))),
                }))))), ..Default::default()
            }))))).collect(), total_pages: Some(pages.len() as i64),
        }));
        let mut document = ir::Document::from_parts(root, Default::default(), Default::default()).unwrap();
        for (page_index, lines) in pages.iter().enumerate() {
            {
                let mut view = document.view::<ir::LayoutParserView>();
                let page = view.document().page_at(&view, page_index).unwrap();
                let layouts = lines.iter().map(|line| line.0).collect::<std::collections::BTreeSet<_>>().into_iter().map(|id| {
                    let group: Vec<_> = lines.iter().filter(|line| line.0 == id).collect();
                    let x = group.iter().map(|line| line.1).fold(f64::INFINITY, f64::min);
                    let y = group.iter().map(|line| line.2).fold(f64::INFINITY, f64::min);
                    let top = group.iter().map(|line| line.2 + 8.0).fold(f64::NEG_INFINITY, f64::max);
                    let x2 = group.iter().map(|line| line.1 + line.3.chars().count() as f64 * 5.0).fold(f64::NEG_INFINITY, f64::max);
                    let title = group.iter().all(|line| line.3 == "Appendix A");
                    ir::PageLayoutInit { id: Some(id), class_name: Some(if title { "title" } else { "plain text" }.into()), r#box: Some(bounds(x - 1.0, y - 1.0, x2 + 1.0, top + 1.0)), ..Default::default() }.into_value()
                }).collect();
                page.set_page_layout(&mut view, layouts).unwrap();
            }
            {
                let mut view = document.view::<ir::ParagraphFinderView>();
                let page = view.document().page_at(&view, page_index).unwrap();
                let chars = lines.iter().flat_map(|(_, x, y, text)| text.chars().enumerate().map(move |(index, character)| {
                    let left = x + index as f64 * 5.0;
                    ir::PdfCharacterInit { char_unicode: Some(character.to_string()), pdf_character_id: Some(character as i64),
                        r#box: Some(bounds(left, *y, left + 5.0, y + 8.0)),
                        visual_bbox: Some(ir::VisualBboxInit { r#box: Some(bounds(left, *y, left + 5.0, y + 8.0)) }.into_value()),
                        pdf_style: Some(ir::PdfStyleInit { font_id: Some("regular".into()), font_size: Some(10.0), ..Default::default() }.into_value()),
                        ..Default::default() }.into_value()
                })).collect();
                page.set_pdf_character(&mut view, chars).unwrap();
            }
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
        artifact["document"]["page"].as_array().unwrap().iter().map(|page| page["pdf_paragraph"].as_array().unwrap().iter().map(|paragraph| (
            paragraph["unicode"].as_str().unwrap_or("").to_owned(), paragraph["layout_label"].as_str().unwrap_or("").to_owned(), paragraph["layout_id"].as_i64(),
        )).collect()).collect()
    }
}

fn pages<'a>(fragment: &'a str, next_number: &'a str) -> Vec<Vec<(i64, f64, f64, &'a str)>> {
    vec![vec![
        (1, 30.0, 114.0, "1. Vale, A. Title. Journal 1, 10-20 (2020). "),
        (1, 30.0, 102.0, "2. Moss, B. Title. Journal 2, 30-40 (2021). "),
        (1, 30.0, 90.0, "3. Reed, C. An unfinished title "),
        (2, 710.0, 730.0, fragment),
        (3, 710.0, 718.0, next_number),
        (3, 710.0, 706.0, "5. May, E. Title. Journal 5, 90-99 (2024). "),
        (3, 710.0, 694.0, "6. Lee, F. Title. Journal 6, 20-30 (2025)."),
    ]]
}

fn label<'a>(result: &'a [Vec<(String, String, Option<i64>)>], text: &str) -> &'a str {
    &result.iter().flatten().find(|entry| entry.0.contains(text)).unwrap().1
}

#[test]
fn wide_page_continuation_requires_review() {
    let result = fixture::run_precise(&pages("continued. Journal 3, 50-60 (2022). ", "4. Lane, D. Title. Journal 4, 70-80 (2023). "), Some((10.0, 10.0, 1200.0, 810.0)));
    assert_eq!(label(&result, "3. Reed"), "bibliography_unverified", "{result:?}");
    assert_eq!(label(&result, "continued."), "bibliography_unverified", "{result:?}");
    assert_eq!(label(&result, "4. Lane"), "bibliography", "{result:?}");
}

#[test]
fn wide_missing_or_invalid_crop_and_nonpublication_text_do_not_extend_protection() {
    for crop in [None, Some((10.0, 10.0, 10.0, 810.0)), Some((10.0, 10.0, f64::NAN, 810.0)), Some((10.0, 10.0, 600.0, 810.0))] {
        let result = fixture::run_precise(&pages("continued. Journal 3, 50-60 (2022). ", "4. Lane, D. Title. Journal 4, 70-80 (2023). "), crop);
        assert_eq!(label(&result, "3. Reed"), "bibliography", "{result:?}");
        assert_ne!(label(&result, "continued."), "bibliography_unverified", "{result:?}");
    }
    let result = fixture::run_precise(&pages("ordinary discussion of results. ", "4. Lane, D. Title. Journal 4, 70-80 (2023). "), Some((10.0, 10.0, 1200.0, 810.0)));
    assert_ne!(label(&result, "ordinary discussion"), "bibliography_unverified", "{result:?}");
}

#[test]
fn wide_nonconsecutive_reference_does_not_extend_protection() {
    let result = fixture::run_precise(&pages("continued. Journal 3, 50-60 (2022). ", "7. Lane, D. Title. Journal 4, 70-80 (2023). "), Some((10.0, 10.0, 1200.0, 810.0)));
    assert_ne!(label(&result, "continued."), "bibliography_unverified", "{result:?}");
}

#[test]
fn wide_intervening_title_does_not_extend_protection() {
    let mut input = pages("continued. Journal 3, 50-60 (2022). ", "4. Lane, D. Title. Journal 4, 70-80 (2023). ");
    input[0].insert(4, (4, 710.0, 724.0, "Appendix A"));
    let result = fixture::run_precise(&input, Some((10.0, 10.0, 1200.0, 810.0)));
    assert_ne!(label(&result, "continued."), "bibliography_unverified", "{result:?}");
}

#[test]
fn wide_different_pages_do_not_use_wide_column_rule() {
    let mut input = pages("continued. Journal 3, 50-60 (2022). ", "4. Lane, D. Title. Journal 4, 70-80 (2023). ");
    let right = input[0].split_off(3);
    input.push(right);
    let result = fixture::run_precise(&input, Some((10.0, 10.0, 1200.0, 810.0)));
    assert_ne!(label(&result, "continued."), "bibliography_unverified", "{result:?}");
}

#[test]
fn wide_reference_shaped_body_is_ambiguous() {
    let result = fixture::run_precise(&pages("ordinary discussion cites Journal 3, 50-60 (2022). ", "4. Lane, D. Title. Journal 4, 70-80 (2023). "), Some((10.0, 10.0, 1200.0, 810.0)));
    assert_eq!(label(&result, "ordinary discussion"), "bibliography_unverified", "{result:?}");
}

#[test]
fn wide_completed_entry_and_reversed_columns_do_not_extend_protection() {
    let mut input = pages("continued. Journal 3, 50-60 (2022). ", "4. Lane, D. Title. Journal 4, 70-80 (2023). ");
    input[0][2].3 = "3. Reed, C. Complete title. Journal 3, 50-60 (2022). ";
    let result = fixture::run_precise(&input, Some((10.0, 10.0, 1200.0, 810.0)));
    assert_eq!(label(&result, "3. Reed"), "bibliography", "{result:?}");
    assert_ne!(label(&result, "continued."), "bibliography_unverified", "{result:?}");
    let mut input = pages("continued. Journal 3, 50-60 (2022). ", "4. Lane, D. Title. Journal 4, 70-80 (2023). ");
    for line in &mut input[0] { line.1 = if line.1 == 30.0 { 710.0 } else { 30.0 }; }
    let result = fixture::run_precise(&input, Some((10.0, 10.0, 1200.0, 810.0)));
    assert_ne!(label(&result, "continued."), "bibliography_unverified", "{result:?}");
}

fn merged_pages<'a>(fragment: &'a str, next: &'a str) -> Vec<Vec<(i64, f64, f64, &'a str)>> {
    let mut input = pages(fragment, next);
    input[0].truncate(5);
    input[0][4].0 = 2;
    input
}

#[test]
fn merged_wide_continuation_and_next_entry_are_quarantined_together() {
    let input = merged_pages("continued. Journal 3, 50-60 (2022). ", "4. Lane, D. Title. Journal 4, 70-80 (2023). ");
    let result = fixture::run_precise(&input, Some((10.0, 10.0, 1200.0, 810.0)));
    assert_eq!(label(&result, "3. Reed"), "bibliography_unverified", "{result:?}");
    let merged = result[0].iter().find(|entry| entry.0.contains("continued.")).unwrap();
    assert!(merged.0.contains("4. Lane"), "{result:?}");
    assert_eq!(merged.1, "bibliography_unverified", "{result:?}");
}

#[test]
fn merged_wide_rejects_missing_invalid_outside_and_nonfinite_crop() {
    let input = merged_pages("continued. Journal 3, 50-60 (2022). ", "4. Lane, D. Title. Journal 4, 70-80 (2023). ");
    for crop in [None, Some((10.0, 10.0, 10.0, 810.0)), Some((10.0, 10.0, f64::NAN, 810.0)), Some((10.0, 10.0, 800.0, 810.0))] {
        let result = fixture::run_precise(&input, crop);
        assert_eq!(label(&result, "3. Reed"), "bibliography", "{result:?}");
        assert_eq!(label(&result, "continued."), "plain text", "{result:?}");
    }
}

#[test]
fn merged_wide_rejects_ordinary_text_and_nonconsecutive_number() {
    for (fragment, next) in [
        ("ordinary discussion of results. ", "4. Lane, D. Title. Journal 4, 70-80 (2023). "),
        ("continued. Journal 3, 50-60 (2022). ", "7. Lane, D. Title. Journal 4, 70-80 (2023). "),
    ] {
        let result = fixture::run_precise(&merged_pages(fragment, next), Some((10.0, 10.0, 1200.0, 810.0)));
        assert_eq!(label(&result, "3. Reed"), "bibliography", "{result:?}");
        assert_eq!(label(&result, fragment.trim()), "plain text", "{result:?}");
    }
}

#[test]
fn merged_wide_rejects_reverse_direction_and_intervening_heading() {
    let mut input = merged_pages("continued. Journal 3, 50-60 (2022). ", "4. Lane, D. Title. Journal 4, 70-80 (2023). ");
    for line in &mut input[0] { line.1 = if line.1 == 30.0 { 710.0 } else { 30.0 }; }
    let result = fixture::run_precise(&input, Some((10.0, 10.0, 1200.0, 810.0)));
    assert_eq!(label(&result, "continued."), "plain text", "{result:?}");
    let mut input = merged_pages("continued. Journal 3, 50-60 (2022). ", "4. Lane, D. Title. Journal 4, 70-80 (2023). ");
    input[0].insert(3, (3, 710.0, 746.0, "Appendix A"));
    let result = fixture::run_precise(&input, Some((10.0, 10.0, 1200.0, 810.0)));
    assert_eq!(label(&result, "continued."), "plain text", "{result:?}");
}

#[test]
fn merged_wide_reference_shaped_body_remains_ambiguous() {
    let input = merged_pages("ordinary discussion cites Journal 3, 50-60 (2022). ", "4. Lane, D. Title. Journal 4, 70-80 (2023). ");
    let result = fixture::run_precise(&input, Some((10.0, 10.0, 1200.0, 810.0)));
    assert_eq!(label(&result, "ordinary discussion"), "bibliography_unverified", "{result:?}");
}

#[test]
fn merged_wide_rejects_intervening_body_and_distant_next_line() {
    let mut input = merged_pages("continued. Journal 3, 50-60 (2022). ", "4. Lane, D. Title. Journal 4, 70-80 (2023). ");
    input[0].insert(3, (3, 30.0, 76.0, "Ordinary intervening body text."));
    let result = fixture::run_precise(&input, Some((10.0, 10.0, 1200.0, 810.0)));
    assert_eq!(label(&result, "continued."), "plain text", "{result:?}");
    let mut input = merged_pages("continued. Journal 3, 50-60 (2022). ", "4. Lane, D. Title. Journal 4, 70-80 (2023). ");
    input[0][4].2 = 680.0;
    let result = fixture::run_precise(&input, Some((10.0, 10.0, 1200.0, 810.0)));
    assert_ne!(label(&result, "continued."), "bibliography_unverified", "{result:?}");
}

#[test]
fn merged_wide_rejects_incomplete_next_entry() {
    let input = merged_pages("continued. Journal 3, 50-60 (2022). ", "4. Ordinary numbered discussion.");
    let result = fixture::run_precise(&input, Some((10.0, 10.0, 1200.0, 810.0)));
    assert_eq!(label(&result, "continued."), "plain text", "{result:?}");
}
