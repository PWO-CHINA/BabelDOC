mod fixture {
    include!("reference_layout_multiformat.rs");

    pub fn run_layout(pages: &[Vec<(i64, f64, f64, &str)>]) -> Vec<Vec<(String, String, Option<i64>)>> {
        run_with_crop(pages, Some((0.0, 0.0, 1000.0, 800.0)))
    }
    pub fn run_crop(pages: &[Vec<(i64, f64, f64, &str)>], crop: Option<(f64, f64, f64, f64)>) -> Vec<Vec<(String, String, Option<i64>)>> {
        run_with_crop(pages, crop)
    }
    pub fn run_crops(pages: &[Vec<(i64, f64, f64, &str)>], crops: &[Option<(f64, f64, f64, f64)>]) -> Vec<Vec<(String, String, Option<i64>)>> {
        run_with_crops(pages, crops)
    }
}

#[test]
fn valid_page_crop_still_enforces_its_own_edge_when_other_is_missing() {
    let crop = Some((0.0, 0.0, 1000.0, 800.0));
    let make = |previous_y, next_y| vec![
        vec![(1, 20.0, previous_y + 24.0, "1. Vale, A. Title. Journal 1, 10-20 (2020). "),
             (1, 20.0, previous_y + 12.0, "2. Moss, B. Title. Journal 2, 30-40 (2021). "),
             (1, 20.0, previous_y, "3. Reed, C. A title that continues")],
        vec![(1, 20.0, next_y, "across pages. Journal 3, 50-60 (2022)."),
             (2, 20.0, next_y - 12.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023).")],
    ];
    let previous_not_edge = fixture::run_crops(&make(400.0, 700.0), &[crop, None]);
    assert_eq!(label(&previous_not_edge, 1, "across pages"), "plain text");
    let next_not_edge = fixture::run_crops(&make(96.0, 400.0), &[None, crop]);
    assert_eq!(label(&next_not_edge, 1, "across pages"), "plain text");
    let mut outside_following = make(96.0, 700.0);
    outside_following[1][1].1 = 1100.0;
    let result = fixture::run_crops(&outside_following, &[None, crop]);
    assert_eq!(label(&result, 1, "across pages"), "plain text", "{result:?}");
}

#[test]
fn missing_crop_does_not_quarantine_unrelated_body_or_heading() {
    for candidate in ["Ordinary body text without publication details.", "Appendix A"] {
        let pages = vec![
            vec![(1, 20.0, 120.0, "1. Vale, A. Title. Journal 1, 10-20 (2020). "),
                 (1, 20.0, 108.0, "2. Moss, B. Title. Journal 2, 30-40 (2021). "),
                 (1, 20.0, 96.0, "3. Reed, C. An unfinished title")],
            vec![(if candidate == "Appendix A" {99} else {1}, 20.0, 700.0, candidate),
                 (2, 20.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023).")],
        ];
        let result = fixture::run_crop(&pages, None);
        assert_ne!(label(&result, 1, candidate), "bibliography_unverified", "{result:?}");
    }
}

#[test]
fn missing_crop_quarantines_merged_author_year_candidate_without_splitting() {
    let pages = vec![
        vec![(99, 20.0, 700.0, "REFERENCES")],
        vec![(1, 20.0, 120.0, "Smith, A. (2020). A study. Journal of Studies 12, 101-110. "),
             (1, 20.0, 108.0, "Taylor, C. (2021). Another study. Journal of Studies 13, 201-210. "),
             (1, 20.0, 96.0, "Reed, C. (2022). A title that continues")],
        vec![(1, 20.0, 700.0, "across pages. Journal of Studies 14, 301-310. "),
             (1, 20.0, 688.0, "Lane, D. (2023). A further study. Journal of Studies 15, 401-410.")],
    ];
    let result = fixture::run_crop(&pages, None);
    assert_eq!(label(&result, 1, "A title that continues"), "bibliography_unverified", "{result:?}");
    assert_eq!(label(&result, 2, "across pages"), "bibliography_unverified", "{result:?}");
    assert!(result[2].iter().any(|entry| entry.0.contains("across pages") && entry.0.contains("Lane, D.")), "{result:?}");
}

#[test]
fn missing_crop_quarantines_numbered_candidate_after_layout_splits() {
    let pages = vec![
        vec![(1, 20.0, 120.0, "1. Vale, A. Title. Journal 1, 10-20 (2020). "),
             (1, 20.0, 108.0, "2. Moss, B. Title. Journal 2, 30-40 (2021). "),
             (1, 20.0, 96.0, "3. Reed, C. A title that continues")],
        vec![(1, 20.0, 700.0, "across pages. Journal 3, 50-60 (2022). "),
             (1, 20.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023).")],
    ];
    let result = fixture::run_crop(&pages, None);
    assert_eq!(label(&result, 0, "A title that continues"), "bibliography_unverified", "{result:?}");
    assert_eq!(label(&result, 1, "across pages"), "bibliography_unverified", "{result:?}");
    assert_eq!(label(&result, 1, "4. Lane"), "bibliography", "{result:?}");
}

#[test]
fn missing_crop_requires_ordered_aligned_numbered_candidate() {
    for (fragment_x, fragment_y, next_x, next_y, text, quarantine) in [
        (20.0, 700.0, 20.0, 688.0, "continuation. Journal 3, 50-60 (2022).", true),
        (100.0, 700.0, 100.0, 688.0, "continuation. Journal 3, 50-60 (2022).", false),
        (20.0, 688.0, 20.0, 700.0, "continuation. Journal 3, 50-60 (2022).", false),
        (20.0, 700.0, 20.0, 688.0, "Ordinary discussion without publication details.", false),
        (20.0, 700.0, 20.0, 688.0, "Ordinary discussion of Journal 3, 50-60 (2022).", true),
    ] {
        let pages = vec![
            vec![(1, 20.0, 120.0, "1. Vale, A. Title. Journal 1, 10-20 (2020). "),
                 (1, 20.0, 108.0, "2. Moss, B. Title. Journal 2, 30-40 (2021). "),
                 (1, 20.0, 96.0, "3. Reed, C. An unfinished title")],
            vec![(1, fragment_x, fragment_y, text),
                 (2, next_x, next_y, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023).")],
        ];
        let result = fixture::run_crop(&pages, None);
        assert_eq!(label(&result, 1, text) == "bibliography_unverified", quarantine, "{result:?}");
    }
}

#[test]
fn page_edge_detection_requires_finite_crop_and_honors_its_origin() {
    let pages = [
        vec![
            (1, 120.0, 220.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
            (1, 120.0, 208.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
            (1, 120.0, 196.0, "3. Reed, C. A title that continues"),
        ],
        vec![
            (1, 120.0, 800.0, "across pages. Journal 3, 50-60 (2022)."),
            (2, 120.0, 788.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        ],
    ];
    let crop = Some((100.0, 100.0, 1100.0, 900.0));
    let good = fixture::run_crop(&pages, crop);
    assert_eq!(label(&good, 1, "across pages"), "bibliography_unverified", "{good:?}");
    for invalid in [None, Some((100.0, 100.0, 1100.0, f64::NAN)), Some((100.0, 100.0, 1100.0, 100.0))] {
        let result = fixture::run_crop(&pages, invalid);
        assert_eq!(label(&result, 1, "across pages"), "bibliography_unverified", "{result:?}");
        assert_eq!(label(&result, 0, "A title that continues"), "bibliography_unverified", "{result:?}");
    }
    let mut middle = pages.clone();
    for line in &mut middle[0] { line.2 += 300.0; }
    let result = fixture::run_crop(&middle, crop);
    assert_eq!(label(&result, 1, "across pages"), "plain text", "{result:?}");
}

#[test]
fn standalone_doi_requires_verified_page_edges() {
    let pages = [
        vec![
            (1, 20.0, 120.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
            (1, 20.0, 108.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
            (1, 20.0, 96.0, "3. Reed, C. Finished title. Journal 3, 50-60 (2022)."),
        ],
        vec![
            (1, 20.0, 700.0, "https://doi.org/10.1234/example"),
            (2, 20.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        ],
    ];
    let crop = Some((0.0, 0.0, 1000.0, 800.0));
    let result = fixture::run_crop(&pages, crop);
    assert_eq!(label(&result, 1, "doi.org"), "bibliography_unverified", "{result:?}");
    let result = fixture::run_crop(&pages, None);
    assert!(!matches!(label(&result, 1, "doi.org"), "bibliography" | "bibliography_unverified"), "{result:?}");
    let mut middle = pages.clone();
    for line in &mut middle[0] { line.2 += 300.0; }
    let result = fixture::run_crop(&middle, crop);
    assert!(!matches!(label(&result, 1, "doi.org"), "bibliography" | "bibliography_unverified"), "{result:?}");
}

fn label<'a>(result: &'a [Vec<(String, String, Option<i64>)>], page: usize, text: &str) -> &'a str {
    let entries: Vec<_> = result[page].iter().filter(|entry| entry.0.contains(text)).collect();
    assert_eq!(entries.len(), 1, "missing or duplicated {text:?}: {result:?}");
    &entries[0].1
}

#[test]
fn numbered_reference_split_across_pages_is_retained_on_each_page() {
    let result = fixture::run_layout(&[
        vec![
            (1, 20.0, 120.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
            (1, 20.0, 108.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
            (1, 20.0, 96.0, "3. Reed, C. A title that continues"),
        ],
        vec![
            (1, 20.0, 700.0, "across pages. Journal 3, 50-60 (2022)."),
            (2, 20.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        ],
    ]);
    assert_eq!(label(&result, 0, "A title that continues"), "bibliography_unverified", "{result:?}");
    assert_eq!(label(&result, 1, "across pages"), "bibliography_unverified", "{result:?}");
    assert!(!result[0].iter().any(|entry| entry.0.contains("across pages")), "{result:?}");
    assert!(!result[1].iter().any(|entry| entry.0.contains("A title that continues")), "{result:?}");
}

#[test]
fn ambiguous_reference_shaped_body_is_retained_for_review() {
    let result = fixture::run_layout(&[
        vec![
            (1, 20.0, 120.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
            (1, 20.0, 108.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
            (1, 20.0, 96.0, "3. Reed, C. An unfinished reference title"),
        ],
        vec![
            (1, 20.0, 700.0, "ordinary body text discusses Journal 3, 50-60 (2022)."),
            (2, 20.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        ],
    ]);
    assert_eq!(label(&result, 1, "ordinary body text"), "bibliography_unverified", "{result:?}");
}

#[test]
fn author_year_split_across_pages_is_retained_on_each_page() {
    let result = fixture::run_layout(&[
        vec![(99, 20.0, 700.0, "REFERENCES AND NOTES")],
        vec![
            (1, 20.0, 120.0, "Smith, A. (2020). A synthetic study. Journal of Studies 12, 101-110. "),
            (1, 20.0, 108.0, "Taylor, C. (2021). Another study. Journal of Studies 13, 201-210. "),
            (1, 20.0, 96.0, "Reed, C. (2022). A title that continues"),
        ],
        vec![
            (1, 20.0, 700.0, "across pages. Journal of Studies 14, 301-310."),
            (2, 20.0, 688.0, "Lane, D. (2023). A further study. Journal of Studies 15, 401-410."),
        ],
    ]);
    assert_eq!(label(&result, 1, "A title that continues"), "bibliography_unverified", "{result:?}");
    assert_eq!(label(&result, 2, "across pages"), "bibliography_unverified", "{result:?}");
    assert_eq!(label(&result, 2, "Lane, D."), "bibliography", "{result:?}");
}

#[test]
fn author_year_inline_or_misaligned_candidate_is_not_a_continuation_boundary() {
    for (continuation, next_x, next_y, next) in [
        ("across pages. Journal of Studies 14, 301-310. Lane, D. (2023). A further study. Journal of Studies 15, 401-410.", 20.0, 688.0, ""),
        ("across pages. Journal of Studies 14, 301-310. ", 60.0, 688.0, "Lane, D. (2023). A further study. Journal of Studies 15, 401-410."),
    ] {
        let result = fixture::run_layout(&[
            vec![(99, 20.0, 700.0, "REFERENCES AND NOTES")],
            vec![
                (1, 20.0, 120.0, "Smith, A. (2020). A synthetic study. Journal of Studies 12, 101-110. "),
                (1, 20.0, 108.0, "Taylor, C. (2021). Another study. Journal of Studies 13, 201-210. "),
                (1, 20.0, 96.0, "Reed, C. (2022). A title that continues"),
            ],
            vec![(1, 20.0, 700.0, continuation), (1, next_x, next_y, next)],
        ]);
        assert_eq!(label(&result, 2, "across pages"), "plain text", "{result:?}");
    }
}

#[test]
fn three_page_ambiguous_fragments_are_retained_for_review() {
    let mut middle = (0..50).map(|index| (1, 20.0, 700.0 - index as f64 * 12.0, "continuation ")).collect::<Vec<_>>();
    middle.push((1, 20.0, 100.0, "middle page"));
    let result = fixture::run_layout(&[
        vec![
            (1, 20.0, 120.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
            (1, 20.0, 108.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
            (1, 20.0, 96.0, "3. Reed, C. A long title that begins"),
        ],
        middle,
        vec![
            (1, 20.0, 700.0, "and concludes. Journal 3, 50-60 (2022)."),
            (2, 20.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        ],
    ]);
    for (page, text) in [(0, "A long title that begins"), (1, "middle page"), (2, "and concludes")] {
        assert_eq!(label(&result, page, text), "bibliography_unverified", "{result:?}");
    }
    assert_eq!(label(&result, 2, "4. Lane"), "bibliography", "{result:?}");
}

#[test]
fn three_page_candidates_require_alignment_sequence_and_plain_middle() {
    for (middle, next_x, next) in [
        ("2. An independent numbered section", 20.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        ("continues through the middle page", 40.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        ("continues through the middle page", 20.0, "5. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        ("Appendix A", 20.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
    ] {
        let mut middle_lines = (0..50).map(|index| (1, 20.0, 700.0 - index as f64 * 12.0, "continuation ")).collect::<Vec<_>>();
        middle_lines.push((if middle == "Appendix A" { 99 } else { 1 }, 20.0, 100.0, middle));
        let result = fixture::run_layout(&[
            vec![
                (1, 20.0, 120.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
                (1, 20.0, 108.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
                (1, 20.0, 96.0, "3. Reed, C. A long title that begins"),
            ],
            middle_lines,
            vec![(1, 20.0, 700.0, "and concludes. Journal 3, 50-60 (2022). "), (1, next_x, 688.0, next)],
        ]);
        assert_ne!(label(&result, 0, "A long title that begins"), "bibliography_unverified", "{result:?}");
    }
}

#[test]
fn ordinary_prose_without_reference_context_stays_translatable() {
    let result = fixture::run_layout(&[
        vec![(1, 20.0, 700.0, "Our experiment began with a long discussion that")],
        vec![(1, 20.0, 700.0, "continues with Journal 3, 50-60 (2022).")],
    ]);
    for (page, text) in [(0, "Our experiment"), (1, "continues with")] {
        assert!(!matches!(label(&result, page, text), "bibliography" | "bibliography_unverified"), "{result:?}");
    }
}

#[test]
fn body_after_completed_reference_at_page_boundary_stays_translatable() {
    let result = fixture::run_layout(&[
        vec![
            (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
            (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
            (1, 20.0, 676.0, "3. Reed, C. Finished title. Journal 3, 50-60 (2022)."),
        ],
        vec![
            (1, 20.0, 700.0, "Ordinary body text follows the completed reference."),
            (2, 20.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        ],
    ]);
    assert!(!matches!(label(&result, 1, "Ordinary body text"), "bibliography" | "bibliography_unverified"), "{result:?}");
}
