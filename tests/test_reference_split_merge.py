from pathlib import Path
from types import SimpleNamespace

import babeldoc.format.pdf.result_merger as merger_module
import babeldoc.reference_review as reference_review
import pytest
from babeldoc.format.pdf.result_merger import ResultMerger
from babeldoc.format.pdf.translation_config import WatermarkOutputMode


class FakeDocument:
    def __init__(self, path=None):
        self.path = path
        self.parts = []

    def insert_pdf(self, document):
        self.parts.append(document.path)


def merger_with_fakes(monkeypatch, tmp_path, events):
    config = SimpleNamespace(get_output_file_path=lambda name: tmp_path / name)
    merger = ResultMerger(config)
    monkeypatch.setattr(merger_module, "Document", FakeDocument)
    monkeypatch.setattr(merger_module.PDFCreater, "subset_fonts_in_subprocess", lambda doc, _config, **_kwargs: doc)
    def save(doc, path, **_kwargs):
        temporary = Path(path)
        events.append(("save", list(doc.parts), temporary))
        temporary.write_bytes(b"synthetic pdf")
    monkeypatch.setattr(merger_module.PDFCreater, "save_pdf_with_timeout", save)
    return merger


@pytest.mark.parametrize("tag", ["merged_mono", "merged_dual"])
def test_report_merge_follows_successful_save_with_exact_part_paths(monkeypatch, tmp_path, tag):
    events = []
    merger = merger_with_fakes(monkeypatch, tmp_path, events)
    parts = [Path("part-2.pdf"), Path("part-4.pdf")]
    monkeypatch.setattr(reference_review, "merge_reference_reviews", lambda output, paths: events.append(("report", output, paths)) or {"status": "verified"}, raising=False)
    output = merger._merge_pdfs(parts, "combined.pdf", tag)
    temporary = events[0][2]
    assert events[0] == ("save", [str(path) for path in parts], temporary)
    assert temporary.name == "output.pdf"
    assert temporary.parent.parent == output.parent and temporary.parent.name.startswith(output.name + ".writing.")
    assert not temporary.parent.exists() and output.read_bytes() == b"synthetic pdf"
    assert events[1:] == [("report", output, parts)]


def test_absent_or_failed_report_never_prevents_pdf_result(monkeypatch, tmp_path, caplog):
    events = []
    merger = merger_with_fakes(monkeypatch, tmp_path, events)
    monkeypatch.setattr(reference_review, "merge_reference_reviews", lambda *_args: None, raising=False)
    assert merger._merge_pdfs(["part.pdf"], "combined.pdf", "merged_dual") == tmp_path / "combined.pdf"
    assert "No verified merged reference report" in caplog.text

    def fail(*_args):
        raise ValueError("synthetic invalid report")

    monkeypatch.setattr(reference_review, "merge_reference_reviews", fail)
    assert merger._merge_pdfs(["part.pdf"], "second.pdf", "merged_dual") == tmp_path / "second.pdf"
    assert "report coverage is unverified" in caplog.text


def test_save_failure_never_calls_report(monkeypatch, tmp_path):
    merger = merger_with_fakes(monkeypatch, tmp_path, [])
    monkeypatch.setattr(merger_module.PDFCreater, "save_pdf_with_timeout", lambda *_args, **_kwargs: (_ for _ in ()).throw(ValueError("save failed")))
    monkeypatch.setattr(reference_review, "merge_reference_reviews", lambda *_args: pytest.fail("report called after failed save"), raising=False)
    with pytest.raises(ValueError, match="save failed"):
        merger._merge_pdfs(["part.pdf"], "combined.pdf", "merged_dual")


def test_empty_parts_do_not_write_report(monkeypatch, tmp_path):
    merger = merger_with_fakes(monkeypatch, tmp_path, [])
    monkeypatch.setattr(reference_review, "merge_reference_reviews", lambda *_args: pytest.fail("report called for empty merge"), raising=False)
    assert merger._merge_pdfs([], "combined.pdf", "merged_dual") is None


@pytest.mark.parametrize("has_report", [False, True])
def test_existing_merged_pdf_rejects_save_before_pdf_changes(monkeypatch, tmp_path, has_report):
    events = []
    merger = merger_with_fakes(monkeypatch, tmp_path, events)
    output = tmp_path / "combined.pdf"
    report = tmp_path / "combined.pdf.reference-review.json"
    output.write_bytes(b"old pdf")
    if has_report:
        report.write_text("old report", encoding="utf-8")
    with pytest.raises(FileExistsError, match="Output PDF or reference report already exists"):
        merger._merge_pdfs(["part.pdf"], "combined.pdf", "merged_dual")
    assert output.read_bytes() == b"old pdf"
    if has_report:
        assert report.read_text(encoding="utf-8") == "old report"
    else:
        assert not report.exists()
    assert not events


def test_concurrent_merged_pdf_creation_does_not_get_overwritten(monkeypatch, tmp_path):
    merger = merger_with_fakes(monkeypatch, tmp_path, [])
    output = tmp_path / "combined.pdf"
    temporary_paths = []

    def save(_doc, path, **_kwargs):
        temporary = Path(path)
        temporary_paths.append(temporary)
        temporary.write_bytes(b"new pdf")
        output.write_bytes(b"concurrent pdf")

    monkeypatch.setattr(merger_module.PDFCreater, "save_pdf_with_timeout", save)
    monkeypatch.setattr(reference_review, "merge_reference_reviews",
                        lambda *_args: pytest.fail("report must not run after publication failure"))
    with pytest.raises(FileExistsError):
        merger._merge_pdfs(["part.pdf"], "combined.pdf", "merged_dual")
    assert output.read_bytes() == b"concurrent pdf"
    assert len(temporary_paths) == 1 and not temporary_paths[0].parent.exists()


def test_empty_merged_pdf_is_not_published(monkeypatch, tmp_path):
    merger = merger_with_fakes(monkeypatch, tmp_path, [])
    output = tmp_path / "combined.pdf"
    temporary_paths = []

    def save(_doc, path, **_kwargs):
        temporary = Path(path)
        temporary_paths.append(temporary)
        temporary.write_bytes(b"")

    monkeypatch.setattr(merger_module.PDFCreater, "save_pdf_with_timeout", save)
    monkeypatch.setattr(reference_review, "merge_reference_reviews",
                        lambda *_args: pytest.fail("report must not run after empty save"))
    with pytest.raises(OSError, match="nonempty file"):
        merger._merge_pdfs(["part.pdf"], "combined.pdf", "merged_dual")
    assert not output.exists()
    assert len(temporary_paths) == 1 and not temporary_paths[0].parent.exists()


def test_missing_part_output_is_not_reported_as_a_complete_merge(monkeypatch):
    config = SimpleNamespace(input_file="synthetic.pdf", debug=False, lang_out="zh", no_mono=False,
                             no_dual=True, save_auto_extracted_glossary=False)
    merger = ResultMerger(config)
    calls = []
    monkeypatch.setattr(merger, "_merge_pdfs", lambda *args, **_kwargs: calls.append(args))
    complete = SimpleNamespace(mono_pdf_path="part1.pdf", dual_pdf_path=None,
                               no_watermark_mono_pdf_path="part1.pdf", no_watermark_dual_pdf_path=None,
                               total_seconds=1)
    missing = SimpleNamespace(mono_pdf_path=None, dual_pdf_path=None,
                              no_watermark_mono_pdf_path=None, no_watermark_dual_pdf_path=None,
                              total_seconds=1)
    with pytest.raises(OSError, match="missing mono_pdf_path for part 1"):
        merger.merge_results({0: complete, 1: missing})
    assert not calls


def merge_config(tmp_path, *, no_mono=False, no_dual=True):
    return SimpleNamespace(input_file="synthetic.pdf", debug=False, lang_out="zh",
                           no_mono=no_mono, no_dual=no_dual,
                           watermark_output_mode=WatermarkOutputMode.Watermarked,
                           only_parse_generate_pdf=False,
                           save_auto_extracted_glossary=False,
                           get_output_file_path=lambda name: tmp_path / name)


def part(mono=None, mono_plain=None, dual=None, dual_plain=None):
    return SimpleNamespace(mono_pdf_path=mono, no_watermark_mono_pdf_path=mono_plain,
                           dual_pdf_path=dual, no_watermark_dual_pdf_path=dual_plain,
                           total_seconds=1)


def test_missing_split_result_is_not_silently_discarded(monkeypatch, tmp_path):
    # Aligned with crosspage.17 contract (test_baseline_output_merge.py): all-None fails; skipped None parts are excluded.
    merger = ResultMerger(merge_config(tmp_path))
    with pytest.raises(ValueError, match="No results to merge"):
        merger.merge_results({0: None})
    calls = []
    monkeypatch.setattr(merger, "_merge_pdfs", lambda paths, name, tag: calls.append((tag, paths)) or tmp_path / name)
    merged = merger.merge_results({0: part(mono="part.pdf", mono_plain="part.pdf"), 1: None})
    assert calls == [("merged_mono", ["part.pdf"])]
    assert merged.mono_pdf_path == merged.no_watermark_mono_pdf_path


def test_distinct_dual_outputs_are_merged_to_document_specific_names(monkeypatch, tmp_path):
    merger = ResultMerger(merge_config(tmp_path, no_mono=True, no_dual=False))
    calls = []

    def merge(paths, name, tag):
        calls.append((paths, name, tag))
        return tmp_path / name

    monkeypatch.setattr(merger, "_merge_pdfs", merge)
    result = merger.merge_results({
        0: part(dual="first-watermarked.pdf", dual_plain="first-plain.pdf"),
        1: part(dual="second.pdf", dual_plain="second.pdf"),
    })
    assert result.dual_pdf_path == tmp_path / "synthetic.zh.dual.pdf"
    assert result.no_watermark_dual_pdf_path == tmp_path / "synthetic.no_watermark.zh.dual.pdf"
    assert calls == [
        (["first-watermarked.pdf", "second.pdf"], "synthetic.zh.dual.pdf", "merged_dual"),
        (["first-plain.pdf", "second.pdf"], "synthetic.no_watermark.zh.dual.pdf", "merged_no_watermark_dual"),
    ]


def test_same_part_paths_are_merged_once_and_explicitly_aliased(monkeypatch, tmp_path):
    merger = ResultMerger(merge_config(tmp_path))
    calls = []
    monkeypatch.setattr(merger, "_merge_pdfs", lambda paths, name, **_kwargs: calls.append(paths) or tmp_path / name)
    result = merger.merge_results({0: part(mono="one.pdf", mono_plain="one.pdf"),
                                   1: part(mono="two.pdf", mono_plain="two.pdf")})
    assert result.mono_pdf_path == result.no_watermark_mono_pdf_path
    assert calls == [["one.pdf", "two.pdf"]]


@pytest.mark.parametrize("mode,only_parse,filename", [
    (WatermarkOutputMode.Watermarked, False, "synthetic.zh.mono.pdf"),
    (WatermarkOutputMode.NoWatermark, False, "synthetic.no_watermark.zh.mono.pdf"),
    (WatermarkOutputMode.Both, True, "synthetic.no_watermark.zh.mono.pdf"),
])
def test_single_output_name_follows_original_mode(monkeypatch, tmp_path, mode, only_parse, filename):
    config = merge_config(tmp_path)
    config.watermark_output_mode = mode
    config.only_parse_generate_pdf = only_parse
    merger = ResultMerger(config)
    monkeypatch.setattr(merger, "_merge_pdfs", lambda _paths, name, **_kwargs: tmp_path / name)
    result = merger.merge_results({0: part(mono="one.pdf", mono_plain="one.pdf")})
    assert result.mono_pdf_path == result.no_watermark_mono_pdf_path == tmp_path / filename


def test_both_mode_requires_two_distinct_part_outputs(monkeypatch, tmp_path):
    # Aligned with crosspage.17 contract (test_baseline_output_merge.py::test_both_mode_merges_identical_source_aliases_to_distinct_files).
    config = merge_config(tmp_path)
    config.watermark_output_mode = WatermarkOutputMode.Both
    merger = ResultMerger(config)
    calls = []
    monkeypatch.setattr(merger, "_merge_pdfs", lambda paths, name, tag: calls.append((tag, paths, name)) or tmp_path / name)
    merged = merger.merge_results({1: part(mono="one.pdf", mono_plain="one.pdf")})
    assert merged.mono_pdf_path != merged.no_watermark_mono_pdf_path
    assert [c[0] for c in calls] == ["merged_mono", "merged_no_watermark_mono"]


def test_merge_failure_is_not_returned_as_another_output(monkeypatch, tmp_path):
    merger = ResultMerger(merge_config(tmp_path))

    def merge(_paths, name, tag):
        if tag == "merged_no_watermark_mono":
            raise OSError("synthetic merge failure")
        return tmp_path / name

    monkeypatch.setattr(merger, "_merge_pdfs", merge)
    with pytest.raises(OSError, match="synthetic merge failure"):
        merger.merge_results({0: part(mono="watermarked.pdf", mono_plain="plain.pdf")})


def test_later_output_conflict_is_detected_before_any_merge(monkeypatch, tmp_path):
    merger = ResultMerger(merge_config(tmp_path))
    existing = tmp_path / "synthetic.no_watermark.zh.mono.pdf"
    existing.write_bytes(b"previous output")
    monkeypatch.setattr(merger, "_merge_pdfs", lambda *_args, **_kwargs: pytest.fail("must preflight all outputs"))
    with pytest.raises(FileExistsError):
        merger.merge_results({0: part(mono="watermarked.pdf", mono_plain="plain.pdf")})
    assert existing.read_bytes() == b"previous output"
