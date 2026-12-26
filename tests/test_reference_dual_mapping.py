import hashlib
import json
from types import SimpleNamespace

import pymupdf
import pytest
from babeldoc.reference_review import capture_review_hashes
from babeldoc.reference_review import finalize_review
from babeldoc.reference_review import write_dual_review


@pytest.mark.parametrize("first,output_page", [(False, 2), (True, 1)])
def test_alternating_report_maps_translated_page_and_rechecks(tmp_path, first, output_page):
    output = tmp_path / "alternating.pdf"
    with pymupdf.open() as document:
        for page_index in range(2):
            page = document.new_page(width=400, height=200)
            if page_index == output_page - 1:
                page.insert_text((30, 50), "Author, A. Translated title. Journal 1 (2020).")
        document.save(output)
    record = {"page": 0, "id": "synthetic", "box": [20, 140, 350, 170],
              "source": "Author, A. Original title. Journal 1 (2020).", "prefix": "Author, A. ",
              "title": "Original title.", "suffix": " Journal 1 (2020).", "status": "candidate_requires_review"}
    config = SimpleNamespace(reference_review_records={(0, "synthetic"): record})
    report = write_dual_review(output, config, None, [{"page": 1, "kind": "test"}], "alternating", first)
    assert report["references"][0]["output_page"] == output_page
    assert report["references"][0]["metadata_status"] == "text_present"
    assert report["finding_page_space"] == "output"
    assert report["link_findings"] == [{"page": output_page, "kind": "test"}, {"kind": "unverified_dual_link_mapping"}, {"kind": "unverified_reference_coverage"}]
    finalize_review(output, capture_review_hashes(SimpleNamespace(dual_pdf_path=output))[output])
    updated = json.loads(output.with_suffix(".pdf.reference-review.json").read_text(encoding="utf-8"))
    assert updated["references"][0]["metadata_status"] == "text_present"
    assert updated["output_sha256"] == hashlib.sha256(output.read_bytes()).hexdigest()


@pytest.mark.parametrize("first", [False, True])
def test_side_by_side_metadata_remains_unverified_even_after_finalize(tmp_path, first):
    output = tmp_path / "side-by-side.pdf"
    with pymupdf.open() as document:
        page = document.new_page(width=800, height=200)
        page.insert_text((30, 50), "Author, A. Original title. Journal 1 (2020).")
        document.save(output)
    record = {"page": 0, "id": "synthetic", "box": [20, 140, 350, 170],
              "source": "Author, A. Original title. Journal 1 (2020).", "prefix": "Author, A. ",
              "title": "Original title.", "suffix": " Journal 1 (2020)."}
    config = SimpleNamespace(reference_review_records={(0, "synthetic"): record})
    report = write_dual_review(output, config, None, [], "side_by_side", first)
    assert report["references"][0]["metadata_status"] == "unverifiable_page_mapping"
    finalize_review(output, capture_review_hashes(SimpleNamespace(dual_pdf_path=output))[output])
    report = json.loads(output.with_suffix(".pdf.reference-review.json").read_text(encoding="utf-8"))
    assert report["references"][0]["metadata_status"] == "unverifiable_page_mapping"


def test_selected_pages_and_invalid_modes(tmp_path):
    output = tmp_path / "selected.pdf"
    with pymupdf.open() as document:
        document.new_page()
        document.new_page()
        document.save(output)
    records = {(index, str(index)): {"page": index, "id": str(index), "box": [0, 0, 10, 10], "source": "synthetic"}
               for index in (1, 4, 7)}
    config = SimpleNamespace(reference_review_records=records)
    with pytest.raises(ValueError):
        write_dual_review(output, config, [4], [], "invalid", False)
    report = write_dual_review(output, config, [4], [], "alternating", False)
    assert len(report["references"]) == 1
    assert report["references"][0]["page"] == 4
    assert report["references"][0]["output_page"] == 2
