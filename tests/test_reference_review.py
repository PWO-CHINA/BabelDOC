import json
import os
from types import SimpleNamespace

import babeldoc.reference_review as reference_review
import pymupdf
import pytest
from babeldoc.reference_review import capture_review_hashes
from babeldoc.reference_review import finalize_review
from babeldoc.reference_review import finalize_reviews
from babeldoc.reference_review import realign_links
from babeldoc.reference_review import record_result
from babeldoc.reference_review import register
from babeldoc.reference_review import write_review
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


@pytest.mark.skipif(os.name != "nt", reason="Windows file timestamps use different stat precision")
def test_output_and_report_identity_ignore_windows_timestamp_rounding(tmp_path, monkeypatch):
    real_fstat = reference_review.os.fstat

    def rounded_fstat(descriptor):
        stat = real_fstat(descriptor)
        return SimpleNamespace(st_dev=stat.st_dev, st_ino=stat.st_ino, st_size=stat.st_size,
                               st_mtime_ns=stat.st_mtime_ns, st_ctime_ns=stat.st_ctime_ns + 100)

    output = tmp_path / "candidate.pdf"
    with linked_document() as document:
        document.save(output)
    monkeypatch.setattr(reference_review.os, "fstat", rounded_fstat)
    report = write_review(output, SimpleNamespace(), None, [])
    assert report["reference_count"] == 0
    assert output in capture_review_hashes(SimpleNamespace(mono_pdf_path=output))


def test_link_rectangles_follow_their_rendered_targets():
    with linked_document() as document:
        assert realign_links(document, [reference_record()]) == [{"page": 1, "kind": "unverified_link_underline_appearance"}]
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


@pytest.mark.parametrize("label", ["Medline", "PubMed"])
def test_independent_retained_anchor_uses_its_own_verified_geometry(label):
    with pymupdf.open() as document:
        page = document.new_page(width=500, height=200)
        page.insert_text((30, 90), label)
        anchor = page.search_for(label)[0]
        page.insert_link({"kind": pymupdf.LINK_URI, "from": anchor, "uri": "https://pubmed.ncbi.nlm.nih.gov/123"})
        content = document.tobytes()
    with pymupdf.open(stream=content, filetype="pdf") as document:
        rect = document[0].search_for(label)[0]
        record = {"page": 0, "id": "anchor", "source": label,
                  "box": [rect.x0, 200 - rect.y1, rect.x1, 200 - rect.y0]}
        assert realign_links(document, [record]) == [{"page": 1, "kind": "unverified_link_underline_appearance"}]
        with pymupdf.open(stream=document.tobytes(), filetype="pdf") as result:
            assert result[0].get_textbox(result[0].get_links()[0]["from"]) == label


def test_independent_anchor_with_another_text_hit_remains_unmapped():
    with pymupdf.open() as document:
        page = document.new_page(width=500, height=200)
        page.insert_text((30, 90), "Medline")
        page.insert_text((30, 105), "Medline")
        page.insert_link({"kind": pymupdf.LINK_URI, "from": pymupdf.Rect(30, 76, 68, 106),
                          "uri": "https://pubmed.ncbi.nlm.nih.gov/123"})
        content = document.tobytes()
    with pymupdf.open(stream=content, filetype="pdf") as document:
        record = {"page": 0, "id": "anchor", "source": "Medline", "box": [29, 93, 70, 125]}
        assert realign_links(document, [record]) == [{"page": 1, "kind": "unmapped_medline_link", "reference_id": "anchor"}]


def test_independent_anchor_with_multiple_records_remains_unmapped():
    with pymupdf.open() as document:
        page = document.new_page(width=500, height=200)
        page.insert_text((30, 90), "PubMed")
        anchor = page.search_for("PubMed")[0]
        page.insert_link({"kind": pymupdf.LINK_URI, "from": anchor, "uri": "https://pubmed.ncbi.nlm.nih.gov/123"})
        content = document.tobytes()
    with pymupdf.open(stream=content, filetype="pdf") as document:
        rect = document[0].search_for("PubMed")[0]
        record = {"page": 0, "id": "anchor", "source": "PubMed",
                  "box": [rect.x0, 200 - rect.y1, rect.x1, 200 - rect.y0]}
        other = dict(record, id="other")
        assert realign_links(document, [record, other]) == [{"page": 1, "kind": "unmapped_medline_link"}]


@pytest.mark.parametrize("count", [0, 2])
def test_unmatched_or_ambiguous_doi_is_reported(count):
    records = [reference_record() for _ in range(count)]
    with linked_document() as document:
        findings = realign_links(document, records)
        assert {"page": 1, "kind": "unmapped_doi_link"} in findings


def test_no_links_is_not_a_clean_result():
    with pymupdf.open() as document:
        document.new_page(width=500, height=200)
        assert realign_links(document, [reference_record()]) == [{"page": 1, "kind": "no_links"}]


def test_doi_missing_link_coordinates_is_reported(monkeypatch):
    original = pymupdf.Page.get_links

    def missing_coordinates(page):
        links = original(page)
        links[0].pop("from")
        return links

    monkeypatch.setattr(pymupdf.Page, "get_links", missing_coordinates)
    with linked_document() as document:
        findings = realign_links(document, [reference_record()])
        assert {"page": 1, "kind": "unmapped_doi_link", "reference_id": "entry1"} in findings


def test_duplicate_visible_doi_anchors_are_not_silently_relocated():
    document = pymupdf.open()
    page = document.new_page(width=500, height=200)
    page.insert_text((30, 70), "doi:10.1234/example")
    page.insert_text((30, 90), "doi:10.1234/example")
    original_rectangle = pymupdf.Rect(30, 30, 160, 42)
    page.insert_link({"kind": pymupdf.LINK_URI, "from": original_rectangle,
                      "uri": "https://doi.org/10.1234/example"})
    content = document.tobytes()
    document.close()
    with pymupdf.open(stream=content, filetype="pdf") as document:
        findings = realign_links(document, [reference_record()])
        assert {"page": 1, "kind": "unmapped_doi_link", "reference_id": "entry1"} in findings
        assert document[0].get_links()[0]["from"] == original_rectangle


def test_duplicate_compact_doi_anchors_are_not_silently_relocated():
    document = pymupdf.open()
    page = document.new_page(width=500, height=200)
    page.insert_text((30, 70), "doi:10.1234/ example")
    page.insert_text((30, 90), "doi:10.1234/ example")
    original_rectangle = pymupdf.Rect(30, 30, 160, 42)
    page.insert_link({"kind": pymupdf.LINK_URI, "from": original_rectangle,
                      "uri": "https://doi.org/10.1234/example"})
    content = document.tobytes()
    document.close()
    with pymupdf.open(stream=content, filetype="pdf") as document:
        findings = realign_links(document, [reference_record()])
        assert {"page": 1, "kind": "unmapped_doi_link", "reference_id": "entry1"} in findings
        assert document[0].get_links()[0]["from"] == original_rectangle


def test_multiline_compact_doi_does_not_cover_unrelated_content():
    document = pymupdf.open()
    page = document.new_page(width=500, height=200)
    page.insert_text((30, 70), "doi:10.1234/")
    page.insert_text((30, 90), "example")
    page.insert_text((90, 80), "Unrelated text")
    original_rectangle = pymupdf.Rect(30, 30, 160, 42)
    page.insert_link({"kind": pymupdf.LINK_URI, "from": original_rectangle,
                      "uri": "https://doi.org/10.1234/example"})
    content = document.tobytes()
    document.close()
    with pymupdf.open(stream=content, filetype="pdf") as document:
        findings = realign_links(document, [reference_record()])
        assert {"page": 1, "kind": "unmapped_doi_link", "reference_id": "entry1"} in findings
        assert document[0].get_links()[0]["from"] == original_rectangle


def test_single_line_compact_doi_anchor_remains_usable():
    document = pymupdf.open()
    page = document.new_page(width=500, height=200)
    page.insert_text((30, 70), "doi:10.1234/ example")
    page.insert_link({"kind": pymupdf.LINK_URI, "from": pymupdf.Rect(30, 30, 160, 42),
                      "uri": "https://doi.org/10.1234/example"})
    content = document.tobytes()
    document.close()
    with pymupdf.open(stream=content, filetype="pdf") as document:
        findings = realign_links(document, [reference_record()])
        assert findings == [{"page": 1, "kind": "unverified_link_underline_appearance"}]
        assert document[0].get_links()[0]["from"].y0 > 50


def test_unknown_or_failed_translation_is_not_success():
    config = SimpleNamespace()
    register(config, reference_record())
    record_result(config, 0, "entry1", "", False)
    assert config.reference_review_records[(0, "entry1")]["status"] == "original_retained"
    record_result(config, 0, "entry1", "Source title.", True)
    assert config.reference_review_records[(0, "entry1")]["status"] == "original_retained"
    record_result(config, 0, "entry1", "Candidate title.", True)
    assert config.reference_review_records[(0, "entry1")]["status"] == "candidate_requires_review"


def test_duplicate_reference_identity_is_not_silently_discarded():
    config = SimpleNamespace()
    original = reference_record()
    register(config, original)
    record_result(config, 0, "entry1", "Candidate title.", True)
    register(config, reference_record())
    assert config.reference_review_records[(0, "entry1")]["status"] == "candidate_requires_review"
    with pytest.raises(ValueError, match="Conflicting reference records"):
        register(config, {**reference_record(), "source": "Different reference"})
    with pytest.raises(ValueError, match="Conflicting reference records"):
        register(config, {"page": 0, "id": "entry1"})
    with pytest.raises(ValueError, match="Invalid reference record identity"):
        register(config, {**reference_record(), "id": None})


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
    assert {"kind": "unverified_reference_coverage"} in report["link_findings"]
    with pytest.raises(FileExistsError):
        write_review(output, config, None, [])


@pytest.mark.parametrize("existing", [False, True])
def test_failed_atomic_report_publication_preserves_pdf_and_existing_report(tmp_path, monkeypatch, existing):
    output = tmp_path / "candidate.pdf"
    with linked_document() as document:
        document.save(output)
    pdf_bytes = output.read_bytes()
    report_path = output.with_suffix(".pdf.reference-review.json")
    if existing:
        report_path.write_bytes(b"existing report")
    before = set(tmp_path.iterdir())
    link_calls = []

    def fail_link(source, destination):
        link_calls.append((source, destination))
        assert source.exists()
        assert json.loads(source.read_text(encoding="utf-8"))["status"] == "requires_human_review"
        raise OSError("synthetic link failure")

    monkeypatch.setattr(reference_review.os, "link", fail_link)
    with pytest.raises(OSError, match="synthetic link failure"):
        write_review(output, SimpleNamespace(), None, [])
    assert len(link_calls) == 1
    assert set(tmp_path.iterdir()) == before
    assert output.read_bytes() == pdf_bytes
    if existing:
        assert report_path.read_bytes() == b"existing report"
    else:
        assert not report_path.exists()


def test_reference_callbacks_do_not_change_provider_detection():
    config = SimpleNamespace()
    service = RustTranslatorService(SimpleNamespace(do_llm_translate=lambda _value: None), config)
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
    result = SimpleNamespace(mono_pdf_path=output)
    binding = capture_review_hashes(result)[output]
    with pymupdf.open(output) as document:
        document.set_metadata({"producer": "Synthetic final metadata"})
        document.saveIncr()
    assert initial["output_sha256"] != hashlib.sha256(output.read_bytes()).hexdigest()
    finalize_review(output, binding)
    report = json.loads(output.with_suffix(".pdf.reference-review.json").read_text(encoding="utf-8"))
    assert report["output_sha256"] == hashlib.sha256(output.read_bytes()).hexdigest()
    assert report["references"][0]["metadata_status"] == "text_present"
    assert {"kind": "unverified_pdf_postprocessing_provenance"} in report["link_findings"]


def test_used_review_binding_cannot_be_reused_after_finalization(tmp_path):
    config = SimpleNamespace()
    register(config, reference_record())
    output = tmp_path / "candidate.pdf"
    with linked_document() as document:
        document.save(output)
    write_review(output, config, None, [])
    result = SimpleNamespace(mono_pdf_path=output, dual_pdf_path=None,
                             no_watermark_mono_pdf_path=None, no_watermark_dual_pdf_path=None)
    hashes = capture_review_hashes(result)
    with pymupdf.open(output) as document:
        document.set_metadata({"producer": "Synthetic finalization"})
        document.saveIncr()
    finalize_reviews(result, hashes)
    report_path = output.with_suffix(".pdf.reference-review.json")
    original = json.loads(report_path.read_text(encoding="utf-8"))
    with pymupdf.open(output) as document:
        document.set_metadata({"producer": "Synthetic unrelated replacement"})
        document.saveIncr()
    assert output not in capture_review_hashes(result)
    with pytest.raises(ValueError, match="changed"):
        finalize_review(output, hashes[output])
    assert json.loads(report_path.read_text(encoding="utf-8")) == original


def test_pdf_replaced_before_first_finalization_is_marked_with_unknown_provenance(tmp_path):
    import hashlib

    output = tmp_path / "candidate.pdf"
    with linked_document() as document:
        document.save(output)
    config = SimpleNamespace()
    register(config, reference_record())
    write_review(output, config, None, [])
    binding = capture_review_hashes(SimpleNamespace(mono_pdf_path=output))[output]
    replacement = tmp_path / "replacement.pdf"
    with pymupdf.open() as document:
        document.new_page(width=500, height=200)
        document.save(replacement)
    replacement.replace(output)
    finalize_review(output, binding)
    report = json.loads(output.with_suffix(".pdf.reference-review.json").read_text(encoding="utf-8"))
    assert report["output_sha256"] == hashlib.sha256(output.read_bytes()).hexdigest()
    assert {"kind": "unverified_pdf_postprocessing_provenance"} in report["link_findings"]


def test_final_review_rechecks_content_instead_of_only_refreshing_hash(tmp_path):
    config = SimpleNamespace()
    register(config, reference_record())
    output = tmp_path / "candidate.pdf"
    with linked_document() as document:
        document.save(output)
    write_review(output, config, None, [])
    binding = capture_review_hashes(SimpleNamespace(mono_pdf_path=output))[output]
    with pymupdf.open(output) as document:
        document[0].add_redact_annot(pymupdf.Rect(0, 0, 500, 200))
        document[0].apply_redactions()
        document.saveIncr()
    finalize_review(output, binding)
    report = json.loads(output.with_suffix(".pdf.reference-review.json").read_text(encoding="utf-8"))
    assert report["references"][0]["metadata_status"] == "requires_review"


def test_changed_sidecar_cannot_be_rebound_even_with_original_pdf_hash(tmp_path):
    output = tmp_path / "candidate.pdf"
    with linked_document() as document:
        document.save(output)
    config = SimpleNamespace()
    register(config, reference_record())
    report = write_review(output, config, None, [])
    binding = capture_review_hashes(SimpleNamespace(mono_pdf_path=output))[output]
    report_path = output.with_suffix(".pdf.reference-review.json")
    report["references"][0]["source"] = "Replacement content"
    report_path.write_text(json.dumps(report), encoding="utf-8")
    changed = report_path.read_bytes()
    with pytest.raises(ValueError, match="changed"):
        finalize_review(output, binding)
    assert report_path.read_bytes() == changed


def test_bad_report_does_not_block_other_output_capture_or_finalization(tmp_path):
    good, bad = tmp_path / "good.pdf", tmp_path / "bad.pdf"
    for output in (good, bad):
        with linked_document() as document:
            document.save(output)
        config = SimpleNamespace()
        register(config, reference_record())
        write_review(output, config, None, [])
    result = SimpleNamespace(mono_pdf_path=good, dual_pdf_path=bad)
    bad_report = bad.with_suffix(".pdf.reference-review.json")
    bad_report.write_text("{invalid", encoding="utf-8")
    bindings = capture_review_hashes(result)
    assert good in bindings and bad not in bindings
    with pymupdf.open(good) as document:
        document.set_metadata({"producer": "Synthetic final metadata"})
        document.saveIncr()
    finalize_reviews(result, bindings)
    report = json.loads(good.with_suffix(".pdf.reference-review.json").read_text(encoding="utf-8"))
    import hashlib
    assert report["output_sha256"] == hashlib.sha256(good.read_bytes()).hexdigest()
    assert bad_report.read_text(encoding="utf-8") == "{invalid"


def test_failed_finalization_does_not_block_other_output(tmp_path):
    good, bad = tmp_path / "good.pdf", tmp_path / "bad.pdf"
    for output in (good, bad):
        with linked_document() as document:
            document.save(output)
        config = SimpleNamespace()
        register(config, reference_record())
        write_review(output, config, None, [])
    result = SimpleNamespace(mono_pdf_path=good, dual_pdf_path=bad)
    bindings = capture_review_hashes(result)
    bad_report = bad.with_suffix(".pdf.reference-review.json")
    bad_report.write_text("{invalid", encoding="utf-8")
    with pymupdf.open(good) as document:
        document.set_metadata({"producer": "Synthetic final metadata"})
        document.saveIncr()
    finalize_reviews(result, bindings)
    report = json.loads(good.with_suffix(".pdf.reference-review.json").read_text(encoding="utf-8"))
    import hashlib
    assert report["output_sha256"] == hashlib.sha256(good.read_bytes()).hexdigest()
    assert bad_report.read_text(encoding="utf-8") == "{invalid"


def test_pdf_change_during_finalization_does_not_rebind_report(tmp_path, monkeypatch):
    import babeldoc.reference_review as review

    output = tmp_path / "candidate.pdf"
    with linked_document() as document:
        document.save(output)
    config = SimpleNamespace()
    register(config, reference_record())
    write_review(output, config, None, [])
    binding = capture_review_hashes(SimpleNamespace(mono_pdf_path=output))[output]
    report_path = output.with_suffix(".pdf.reference-review.json")
    original = report_path.read_bytes()
    digest = review._pdf_digest
    calls = 0

    def changing_digest(path):
        nonlocal calls
        calls += 1
        if calls == 2:
            with pymupdf.open(output) as document:
                document.set_metadata({"producer": "Changed during finalization"})
                document.saveIncr()
        return digest(path)

    monkeypatch.setattr(review, "_pdf_digest", changing_digest)
    with pytest.raises(ValueError, match="changed during"):
        finalize_review(output, binding)
    assert report_path.read_bytes() == original


def test_relocated_links_preserve_existing_graphics():
    with linked_document() as document:
        page = document[0]
        page.draw_rect(pymupdf.Rect(35, 40, 155, 40.12), color=None, fill=(0, 0, 1))
        page.draw_rect(pymupdf.Rect(300, 160, 350, 160.12), color=None, fill=(0, 0, 1))
        original_text = page.get_text()
        original_targets = [link["uri"] for link in page.get_links()]
        assert realign_links(document, [reference_record()]) == [{"page": 1, "kind": "unverified_link_underline_appearance"}]
        with pymupdf.open(stream=document.tobytes(), filetype="pdf") as result:
            assert result[0].get_text() == original_text
            assert [link["uri"] for link in result[0].get_links()] == original_targets
            assert len(result[0].get_drawings()) == 2
            assert [drawing["rect"].x0 for drawing in result[0].get_drawings()] == [35, 300]
            links = result[0].get_links()
            assert "10.1234/example" in result[0].get_textbox(links[0]["from"])
            assert result[0].get_textbox(links[1]["from"]) == "Medline"


def test_realigning_links_does_not_delete_unrelated_annotation():
    with linked_document() as document:
        page = document[0]
        page.draw_rect(pymupdf.Rect(35, 40, 155, 40.12), color=None, fill=(0, 0, 1))
        annotation = page.add_text_annot((280, 140), "Synthetic note")
        annotation_id = annotation.xref
        original_targets = [link["uri"] for link in page.get_links()]
        assert realign_links(document, [reference_record()]) == [{"page": 1, "kind": "unverified_link_underline_appearance"}]
        with pymupdf.open(stream=document.tobytes(), filetype="pdf") as result:
            notes = list(result[0].annots() or [])
            assert len(notes) == 1
            assert notes[0].xref == annotation_id
            assert notes[0].info["content"] == "Synthetic note"
            assert [link["uri"] for link in result[0].get_links()] == original_targets


def test_existing_redaction_is_not_applied_when_links_are_relocated():
    with linked_document() as document:
        page = document[0]
        page.draw_rect(pymupdf.Rect(35, 40, 155, 40.12), color=None, fill=(0, 0, 1))
        page.add_redact_annot(pymupdf.Rect(10, 10, 40, 30))
        original_text = page.get_text()
        assert realign_links(document, [reference_record()]) == [{"page": 1, "kind": "unverified_link_underline_appearance"}]
        with pymupdf.open(stream=document.tobytes(), filetype="pdf") as result:
            assert result[0].get_text() == original_text
            assert any(item.type[0] == pymupdf.PDF_ANNOT_REDACT for item in result[0].annots() or [])
