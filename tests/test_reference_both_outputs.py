import hashlib
import json
from types import SimpleNamespace

import babeldoc.format.pdf.high_level as high_level
import pymupdf
import pytest
from babeldoc.format.pdf.translation_config import TranslateResult
from babeldoc.format.pdf.translation_config import WatermarkOutputMode
from babeldoc.reference_review import write_review


def create_pdf(path):
    with pymupdf.open() as document:
        document.new_page()
        document.save(path)


def config():
    return SimpleNamespace(watermark_output_mode=WatermarkOutputMode.Both, lang_out="zh")


@pytest.mark.parametrize("mode", list(WatermarkOutputMode))
def test_first_retained_split_keeps_requested_mode(mode):
    assert high_level._split_part_watermark_mode(mode, False) == mode
    assert high_level._split_part_watermark_mode(mode, True) == WatermarkOutputMode.NoWatermark


def test_split_configs_do_not_share_old_or_other_part_reference_records():
    shared_context = object()
    source = SimpleNamespace(reference_review_records={(0, "paragraph-0"): "old"},
                             shared_context_cross_split_part=shared_context)
    first = high_level._copy_split_config(source, 1)
    second = high_level._copy_split_config(source, 2)
    first.reference_review_records[(0, "paragraph-0")] = "first"
    assert source.reference_review_records == {(0, "paragraph-0"): "old"}
    assert second.reference_review_records == {}
    assert first.shared_context_cross_split_part is second.shared_context_cross_split_part is shared_context
    assert (first._capture_part_index, second._capture_part_index) == (1, 2)


def test_both_copy_preserves_basename_and_copies_matching_report(tmp_path):
    source = tmp_path / "paper.no_watermark.extra.no_watermark.zh.mono.pdf"
    create_pdf(source)
    write_review(source, SimpleNamespace(), None, [])
    result = TranslateResult(source, None)
    high_level._copy_both_mode_outputs(result, config())
    output = tmp_path / "paper.no_watermark.extra.zh.mono.pdf"
    assert result.mono_pdf_path == output
    assert result.no_watermark_mono_pdf_path == source
    assert output.read_bytes() == source.read_bytes()
    report = json.loads(output.with_suffix(".pdf.reference-review.json").read_text(encoding="utf-8"))
    assert report["output_sha256"] == hashlib.sha256(output.read_bytes()).hexdigest()
    assert {"kind": "unverified_reference_coverage"} in report["link_findings"]


@pytest.mark.parametrize("existing", ["pdf", "report"])
def test_both_copy_preserves_existing_output_or_report(tmp_path, existing):
    source = tmp_path / "paper.no_watermark.zh.mono.pdf"
    create_pdf(source)
    output = tmp_path / "paper.zh.mono.pdf"
    conflict = output if existing == "pdf" else output.with_suffix(".pdf.reference-review.json")
    conflict.write_bytes(b"existing content")
    result = TranslateResult(source, None)
    with pytest.raises(FileExistsError):
        high_level._copy_both_mode_outputs(result, config())
    assert conflict.read_bytes() == b"existing content"
    assert result.mono_pdf_path == source


def test_both_copy_rejects_unexpected_source_name(tmp_path):
    source = tmp_path / "paper.zh.mono.pdf"
    create_pdf(source)
    with pytest.raises(ValueError, match="Unexpected no-watermark output name"):
        high_level._copy_both_mode_outputs(TranslateResult(source, None), config())


def test_both_copy_does_not_publish_a_stale_report(tmp_path):
    source = tmp_path / "paper.no_watermark.zh.mono.pdf"
    create_pdf(source)
    source.with_suffix(".pdf.reference-review.json").write_text("{}", encoding="utf-8")
    result = TranslateResult(source, None)
    high_level._copy_both_mode_outputs(result, config())
    assert result.mono_pdf_path.read_bytes() == source.read_bytes()
    assert not result.mono_pdf_path.with_suffix(".pdf.reference-review.json").exists()


def test_both_copy_does_not_overwrite_concurrent_output(tmp_path, monkeypatch):
    source = tmp_path / "paper.no_watermark.zh.mono.pdf"
    create_pdf(source)
    output = tmp_path / "paper.zh.mono.pdf"
    link = high_level.os.link

    def concurrent_link(temporary, destination):
        output.write_bytes(b"concurrent output")
        link(temporary, destination)

    monkeypatch.setattr(high_level.os, "link", concurrent_link)
    with pytest.raises(FileExistsError):
        high_level._copy_both_mode_outputs(TranslateResult(source, None), config())
    assert output.read_bytes() == b"concurrent output"
