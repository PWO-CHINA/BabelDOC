mod fixture {
    use babeldoc_ir_core as ir;
    use babeldoc_p2_stages::stages::paragraph_finder;
    use babeldoc_p2_stages::stages::paragraph_finder_inputs::{FontFace, FontFamily, FontMapper, ParagraphFinderConfig, ParagraphFinderInputs, PrimaryFontFamily, RandomDebugIdSource};
    use babeldoc_p2_stages::{NoopCancellation, NoopProgress, StageContext};
    fn bounds(left: f64, bottom: f64, right: f64, top: f64) -> ir::FieldValue<ir::types::Box> {
        ir::BoxInit { x: Some(left), y: Some(bottom), x2: Some(right), y2: Some(top) }.into_value()
    }

    pub fn classify(pages: &[Vec<(i64, f64, f64, &str)>]) -> Vec<Vec<(String, String, Option<i64>)>> {
        let root = ir::Node::new(ir::NodeData::Document(ir::DataDocument {
            page: pages.iter().map(|_| ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Page(ir::DataPage {
                cropbox: Some(ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Cropbox(ir::DataCropbox {
                    r#box: Some(ir::Edge::Inline(Box::new(ir::Node::new(ir::NodeData::Box(ir::DataBox { x: Some(0.0), y: Some(0.0), x2: Some(1000.0), y2: Some(800.0) }))))),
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
                let chars = lines.iter().flat_map(|(_, line_left, line_bottom, text)| text.chars().enumerate().map(move |(index, character)| {
                    let left = line_left + index as f64 * 5.0;
                    ir::PdfCharacterInit {
                        char_unicode: Some(character.to_string()), pdf_character_id: Some(character as i64),
                        r#box: Some(bounds(left, *line_bottom, left + 5.0, line_bottom + 8.0)),
                        visual_bbox: Some(ir::VisualBboxInit { r#box: Some(bounds(left, *line_bottom, left + 5.0, line_bottom + 8.0)) }.into_value()),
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
}

use babeldoc_p2_stages::translation::automatic_term_extractor::{
    is_bibliography_layout, plan_page, TermParagraphFacts, TermTracking, TrackingPage,
};
use babeldoc_p2_stages::translation::llm_only::{plan_batches, ParagraphFacts, ParagraphId};

#[test]
fn detected_cross_page_fragments_are_excluded_from_llm_and_term_inputs() {
    let pages = fixture::classify(&[
        vec![
            (1, 20.0, 120.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
            (1, 20.0, 108.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
            (1, 20.0, 96.0, "3. Reed, C. A title that continues"),
        ],
        vec![
            (1, 20.0, 700.0, "across pages. Journal 3, 50-60 (2022)."),
            (2, 20.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
            (3, 20.0, 600.0, "A control paragraph discusses quantum sensors."),
        ],
    ]);
    let mut fragments = Vec::new();
    let facts: Vec<Vec<_>> = pages.iter().enumerate().map(|(page, paragraphs)| {
        paragraphs.iter().enumerate().map(|(index, (text, label, _))| {
            if text.contains("A title that continues") || text.contains("across pages") {
                assert_eq!(label, "bibliography_unverified", "{pages:?}");
                fragments.push(ParagraphId { page, index });
            }
            ParagraphFacts { debug_id: Some(format!("{page}-{index}")), unicode: Some(text.clone()),
                layout_label: Some(label.clone()), ..Default::default() }
        }).collect()
    }).collect();
    assert_eq!(fragments.len(), 2);
    let planned: Vec<_> = plan_batches(&facts, 1).into_iter().flat_map(|batch| batch.paragraphs).collect();
    assert!(fragments.iter().all(|fragment| !planned.contains(fragment)));
    let control = facts[1].iter().position(|fact| fact.unicode.as_deref().unwrap().contains("quantum sensors")).unwrap();
    assert!(planned.contains(&ParagraphId { page: 1, index: control }));

    let mut tracking = TermTracking { page: vec![TrackingPage::default(); pages.len()] };
    let mut inputs = Vec::new();
    for (page, paragraphs) in facts.iter().enumerate() {
        let terms: Vec<_> = paragraphs.iter().map(|fact| TermParagraphFacts {
            debug_id: fact.debug_id.clone(), unicode: fact.unicode.clone(),
            bibliography: is_bibliography_layout(fact.layout_label.as_deref()), ..Default::default()
        }).collect();
        let (batches, _) = plan_page(page, &terms, "Chinese", &[], &mut tracking);
        inputs.extend(batches.into_iter().flat_map(|batch| batch.paragraphs));
    }
    assert!(inputs.iter().any(|text| text.contains("quantum sensors")));
    assert!(!inputs.iter().any(|text| text.contains("A title that continues") || text.contains("across pages")));
}
