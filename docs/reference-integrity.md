# Experimental reference integrity patch

This local patch is based on BabelDOC v0.7.1, commit `d922e2b0c5a353bde8731921eb442c07ae75849d`. Its package version is `0.7.1+referencefix.9`; it is not an official upstream release.

## Behavior

- Formula groups may not merge across intervening text. This prevents observed DOI character reordering before a provider receives input.
- Numbered bibliography paragraphs are conservatively separated using consecutive numbering, year/DOI evidence and marker alignment. Unsupported formats are not claimed as protected.
- Verified title spans are sent to the existing provider. Authors, numbering and publication metadata are reconstructed from the source, not from provider responses. Unknown boundaries, empty responses and failures retain original content and remain unverified.
- PDF preparation reconstructs safe web/mail/internal link actions instead of discarding every annotation. Other actions and non-link annotations remain removed. Reference DOI/Medline anchors are relocated; unsupported mappings are reported. Thin blue source underline rectangles covered by reference link rectangles are removed without removing text, images or unrelated drawing objects.
- Monolingual output receives a local `.pdf.reference-review.json` sidecar. It records candidate/fallback states and text-presence checks, not semantic correctness. It is finalized after PDF metadata/postprocessing, with a matching SHA-256. It contains document content and must not be uploaded without permission.

## Verification

Run `cargo test --manifest-path rust/Cargo.toml -p babeldoc-p2-stages --test reference_integrity --locked` and `python -m pytest tests -q`.

On 2026-11-09, an authorized two-page reference-heavy sample was translated through PDFMathTranslate-next 2.10.2 using SiliconFlowFree, English to Chinese, monolingual output, cache bypass and automatic term extraction disabled. A real upstream finish event was received. The accepted run used `0.7.1+referencefix.9` with PyMuPDF 1.28.2.

The reference region contained 39 individually numbered entries, each with a Chinese title/note candidate and preserved metadata text. Both previously corrupted DOI identifiers remained readable. All 81 link annotations retained their original targets; reference anchors were checked against the rendered text. No merged reference paragraphs, clipped reference text or overlapping reference entries were found in the two rendered pages. Source and earlier outputs were not overwritten. The manuscript, its text, outputs and raw logs are not included in this repository.

Local ordinary/LLM/empty/error provider probes also exercise metadata preservation and explicit fallback states. These probes are not real translations. The accepted real-provider result establishes this sample's reference-format regression, not semantic accuracy for every title or reliability for all documents/providers.

## Boundaries

The broader page retains upstream non-reference layout limitations, including a supplementary-material area outside this acceptance scope. This patch does not claim to repair the whole document. Sidecar coverage for bilingual-only and split/merged outputs has not been accepted; those workflows must not infer a quality pass from a missing report. Rotated/cropped pages, other bibliography conventions, general link remapping and independent semantic review remain additional validation work. No upstream publication, release packaging or automatic replacement of an existing installation is implied.
