import json
from types import SimpleNamespace

import pymupdf
import pytest

from babeldoc.reference_review import finalize_review, realign_links, record_result, register, write_review
from babeldoc.rust_translation_service import RustTranslatorService


def reference_record():
    return {
        "page": 0,
        "id": "entry1",
        "source": "1. A. Author, Source title. Journal 1 (2020). doi:10.1234/example Medline",
        "prefix": "1. A. Author, ",
        "title": "Source title.",
        "suffix": " Journal 1 (2020). doi:10.1234/example Medline",
        "box": [20, 50, 480, 180],
    }


def linked_document():
    document = pymupdf.open()
    page = document.new_page(width=500, height=200)
    page.insert_text((30, 70), "1. A. Author, Candidate title.")
    page.insert_text((30, 90), "Journal 1 (2020). doi:10.1234/example Medline")
    page.insert_link({"kind": pymupdf.LINK_URI, "from": pymupdf.Rect(30, 30, 160, 42), "uri": "https://doi.org/10.1234/example"})
    page.insert_link({"kind": pymupdf.LINK_URI, "from": pymupdf.Rect(160, 30, 210, 42), "uri": "https://www.ncbi.nlm.nih.gov/pubmed/123"})
    content = document.tobytes()
    document.close()
    return pymupdf.open(stream=content, filetype="pdf")


def test_link_rectangles_follow_their_rendered_targets():
    with linked_document() as document:
        assert realign_links(document, [reference_record()]) == []
        with pymupdf.open(stream=document.tobytes(), filetype="pdf") as result:
            links = result[0].get_links()
            assert len(links) == 2
            assert "10.1234/example" in result[0].get_textbox(links[0]["from"])
            assert result[0].get_textbox(links[1]["from"]) == "Medline"
            assert all(link["from"].y0 > 70 for link in links)


def test_missing_anchor_is_reported_not_inferred():
    record = reference_record()
    record["box"] = [20, 150, 480, 180]
    with linked_document() as document:
        findings = realign_links(document, [record])
        assert {item["kind"] for item in findings} == {"unmapped_doi_link", "unmapped_medline_link"}


def test_unknown_or_failed_translation_is_not_success():
    config = SimpleNamespace()
    register(config, reference_record())
    record_result(config, 0, "entry1", "", False)
    assert config.reference_review_records[(0, "entry1")]["status"] == "original_retained"
    record_result(config, 0, "entry1", "Source title.", True)
    assert config.reference_review_records[(0, "entry1")]["status"] == "original_retained"
    record_result(config, 0, "entry1", "Candidate title.", True)
    assert config.reference_review_records[(0, "entry1")]["status"] == "candidate_requires_review"


def test_report_checks_rendered_metadata_and_never_claims_semantic_accuracy(tmp_path):
    config = SimpleNamespace()
    register(config, reference_record())
    output = tmp_path / "candidate.pdf"
    with linked_document() as document:
        document.save(output)
    report = write_review(output, config, None, [])
    assert report["references"][0]["metadata_status"] == "text_present"
    assert report["references"][0]["status"] == "no_verified_response"
    assert report["status"] == "requires_human_review"
    assert report["semantic_accuracy_verified"] is False
    with pytest.raises(FileExistsError):
        write_review(output, config, None, [])


def test_reference_callbacks_do_not_change_provider_detection():
    config = SimpleNamespace()
    service = RustTranslatorService(SimpleNamespace(do_llm_translate=lambda value: None), config)
    assert service.supports_llm() is True
    service.reference_register(json.dumps(reference_record()))
    service.reference_result(0, "entry1", "Candidate title.", True)
    assert config.reference_review_records[(0, "entry1")]["status"] == "candidate_requires_review"
    assert RustTranslatorService(SimpleNamespace()).supports_llm() is False


def test_final_review_hash_includes_late_pdf_metadata_changes(tmp_path):
    import hashlib

    config = SimpleNamespace()
    register(config, reference_record())
    output = tmp_path / "candidate.pdf"
    with linked_document() as document:
        document.save(output)
    initial = write_review(output, config, None, [])
    with pymupdf.open(output) as document:
        document.set_metadata({"producer": "Synthetic final metadata"})
        document.saveIncr()
    assert initial["output_sha256"] != hashlib.sha256(output.read_bytes()).hexdigest()
    finalize_review(output)
    report = json.loads(output.with_suffix(".pdf.reference-review.json").read_text(encoding="utf-8"))
    assert report["output_sha256"] == hashlib.sha256(output.read_bytes()).hexdigest()
    assert report["references"][0]["metadata_status"] == "text_present"


def test_final_review_rechecks_content_instead_of_only_refreshing_hash(tmp_path):
    config = SimpleNamespace()
    register(config, reference_record())
    output = tmp_path / "candidate.pdf"
    with linked_document() as document:
        document.save(output)
    write_review(output, config, None, [])
    with pymupdf.open(output) as document:
        document[0].add_redact_annot(pymupdf.Rect(0, 0, 500, 200))
        document[0].apply_redactions()
        document.saveIncr()
    finalize_review(output)
    report = json.loads(output.with_suffix(".pdf.reference-review.json").read_text(encoding="utf-8"))
    assert report["references"][0]["metadata_status"] == "requires_review"


def test_relocated_links_do_not_leave_underlines_in_old_positions():
    with linked_document() as document:
        page = document[0]
        page.draw_rect(pymupdf.Rect(35, 40, 155, 40.12), color=None, fill=(0, 0, 1))
        page.draw_rect(pymupdf.Rect(300, 160, 350, 160.12), color=None, fill=(0, 0, 1))
        original_text = page.get_text()
        original_targets = [link["uri"] for link in page.get_links()]
        assert realign_links(document, [reference_record()]) == []
        with pymupdf.open(stream=document.tobytes(), filetype="pdf") as result:
            assert result[0].get_text() == original_text
            assert [link["uri"] for link in result[0].get_links()] == original_targets
            assert len(result[0].get_drawings()) == 1
            assert result[0].get_drawings()[0]["rect"].x0 == 300
            links = result[0].get_links()
            assert "10.1234/example" in result[0].get_textbox(links[0]["from"])
            assert result[0].get_textbox(links[1]["from"]) == "Medline"
