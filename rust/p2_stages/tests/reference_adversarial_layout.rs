mod fixture {
    include!("reference_layout_multiformat.rs");
    pub fn run_layout(pages: &[Vec<(i64, f64, f64, &str)>]) -> Vec<Vec<(String, String, Option<i64>)>> {
        run(pages)
    }
}

fn assert_label(result: &[Vec<(String, String, Option<i64>)>], page: usize, text: &str, bibliography: bool) {
    let matching: Vec<_> = result[page].iter().filter(|entry| entry.0.contains(text)).collect();
    assert_eq!(matching.len(), 1, "expected one paragraph containing {text:?}: {result:?}");
    if bibliography {
        assert_eq!(matching[0].1, "bibliography", "unexpected label for {text:?}: {result:?}");
    } else {
        assert!(!matches!(matching[0].1.as_str(), "bibliography" | "bibliography_unverified"),
            "unexpected protected label for {text:?}: {result:?}");
    }
}

#[test]
fn adversarial_body_after_final_reference_remains_text() {
    let result = fixture::run_layout(&[vec![
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022). "),
        (1, 20.0, 664.0, "Ordinary body text must remain translatable."),
    ]]);
    assert_label(&result, 0, "Ordinary body text", false);
}

#[test]
fn body_after_last_reference_doi_line_remains_text() {
    let result = fixture::run_layout(&[vec![
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022). "),
        (1, 20.0, 664.0, "doi:10.1234/example "),
        (1, 20.0, 652.0, "Ordinary body after identifier remains translatable."),
    ]]);
    assert_label(&result, 0, "doi:10.1234/example", true);
    assert_label(&result, 0, "Ordinary body after identifier", false);
}

#[test]
fn identifier_prefixed_body_is_not_treated_as_identifier_fragment() {
    let result = fixture::run_layout(&[
        vec![
            (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
            (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
            (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022)."),
        ],
        vec![
            (1, 20.0, 700.0, "doi:10.1234/example is discussed in ordinary text."),
            (2, 20.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        ],
    ]);
    assert_label(&result, 1, "is discussed in ordinary text", false);
}

#[test]
fn adversarial_unrelated_next_number_in_distant_column_remains_text() {
    let result = fixture::run_layout(&[vec![
        (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
        (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
        (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022)."),
        (2, 700.0, 700.0, "4. Lane, D. Ordinary numbered discussion mentions Journal 4, 70-80 (2023)."),
    ]]);
    assert_label(&result, 0, "Ordinary numbered discussion", false);
}

#[test]
fn cross_page_reference_continuation_currently_remains_unprotected() {
    let result = fixture::run_layout(&[
        vec![
            (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
            (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
            (1, 20.0, 676.0, "3. Reed, C. An unfinished reference title"),
        ],
        vec![
            (1, 20.0, 700.0, "continued with journal information only "),
            (2, 20.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        ],
    ]);
    assert_label(&result, 1, "continued with journal information only", false);
}

#[test]
fn cross_page_lowercase_body_is_not_mislabeled_as_continuation() {
    let result = fixture::run_layout(&[
        vec![
            (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
            (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
            (1, 20.0, 676.0, "3. Reed, C. An unfinished reference title"),
        ],
        vec![
            (1, 20.0, 700.0, "ordinary body text mentions a result in 2023."),
            (2, 20.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        ],
    ]);
    assert_label(&result, 1, "ordinary body text", false);
}

#[test]
fn doi_without_page_bounds_is_not_assumed_to_be_a_reference() {
    let result = fixture::run_layout(&[
        vec![
            (1, 20.0, 700.0, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020). "),
            (1, 20.0, 688.0, "2. Moss, B. Invented title. Journal 2, 30-40 (2021). "),
            (1, 20.0, 676.0, "3. Reed, C. Fictional title. Journal 3, 50-60 (2022)."),
        ],
        vec![
            (1, 20.0, 700.0, "https://doi.org/10.1234/example"),
            (2, 20.0, 688.0, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
        ],
    ]);
    assert_label(&result, 1, "https://doi.org/10.1234/example", false);
}
