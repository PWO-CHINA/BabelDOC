import asyncio
import concurrent.futures
import hashlib
import json
import os
import socket
from pathlib import Path
from types import SimpleNamespace

import pymupdf
import pytest
from babeldoc import _rust_il as native
from babeldoc.assets import embedding_assets_metadata
from babeldoc.format.pdf import high_level
from babeldoc.format.pdf.split_manager import PageCountStrategy
from babeldoc.format.pdf.translation_config import TranslateResult
from babeldoc.format.pdf.translation_config import TranslationConfig
from babeldoc.format.pdf.translation_config import WatermarkOutputMode
from babeldoc.rust_run_context import DocumentRunContext
from babeldoc.rust_run_context import PriorityServiceDispatcher
from test_cross_boundary_production import LEFT
from test_cross_boundary_production import RIGHT
from test_cross_boundary_production import SENTENCE
from test_cross_boundary_production import TRANSLATIONS
from test_cross_boundary_production import Layout
from test_cross_boundary_production import LocalWriter
from test_cross_boundary_production import Translator
from test_cross_boundary_production import compact
from test_cross_boundary_production import make_pdf


class OfflineTranslator(Translator):
    def __init__(self, mode):
        super().__init__("page")
        self.mode = mode
        self.baseline_requests = []
        self.boundary_requests = []

    def llm_translate(self, prompt, rate_limit_params=None):
        params = rate_limit_params or {}
        if not params.get("cross_boundary_request"):
            self.baseline_requests.append(prompt)
            if self.mode == "baseline_failure":
                raise ConnectionError("offline synthetic baseline failure")
        else:
            self.boundary_requests.append(prompt)
            if self.mode == "provider_failure" or (self.mode == "first_success" and len(self.boundary_requests) > 2):
                raise ConnectionError("offline synthetic provider failure")
        return super().llm_translate(prompt, rate_limit_params)


def create_context(config, font):
    family = {"normal": ["test"], "script": [], "fallback": ["test"], "base": ["test"]}
    mapper, styles = native.font_mapper_handle_with_source_styles(
        json.dumps(family), json.dumps({"test": str(font)}),
        json.dumps({"test": hashlib.sha3_256(font.read_bytes()).hexdigest()}), None,
    )
    shared = native.SharedContextCrossSplitPart([])
    config.shared_context_cross_split_part = shared
    context = DocumentRunContext(shared, mapper, PriorityServiceDispatcher(None, 1), PriorityServiceDispatcher(None, 1))
    context.font_family = family
    context.font_source_styles = styles
    return context


def run_async_production(tmp_path, monkeypatch, mode, **options):
    source_font = Path("C:/Windows/Fonts/arial.ttf")
    target_font = Path.home() / ".cache/babeldoc/fonts/GoNotoKurrent-Regular.ttf"
    if not source_font.is_file() or not target_font.is_file():
        pytest.skip("local test fonts unavailable")
    source = tmp_path / "source.pdf"
    make_pdf(source, "page", source_font)
    if options.pop("split", False):
        with pymupdf.open(source) as original, pymupdf.open() as combined:
            combined.insert_pdf(original)
            combined.insert_pdf(original)
            split_source = tmp_path / "split-source.pdf"
            combined.save(split_source)
        source = split_source
        options["split_strategy"] = PageCountStrategy(2)
        from babeldoc.format.pdf.document_il.backend.pdf_creater import PDFCreater
        monkeypatch.setattr(PDFCreater, "subset_fonts_in_subprocess", staticmethod(lambda pdf, *_args, **_kwargs: pdf))
        monkeypatch.setattr(PDFCreater, "save_pdf_with_timeout", staticmethod(lambda pdf, path, **_kwargs: pdf.save(path)))
    output = tmp_path / "output"
    output.mkdir()
    working = tmp_path / "working"
    working.mkdir()
    translator = options.pop("translator", OfflineTranslator(mode))
    config_options = {
        "no_dual": True, "min_text_length": 1, "pool_max_workers": 1, "skip_clean": True,
        "skip_scanned_detection": True, "auto_extract_glossary": False,
        "save_auto_extracted_glossary": False, "watermark_output_mode": WatermarkOutputMode.NoWatermark,
        "experimental_cross_page_context": mode != "off", "report_interval": 0.01,
    }
    config_options.update(options)
    config = TranslationConfig(
        translator=translator, input_file=source, lang_in="en", lang_out="Chinese",
        doc_layout_model=object(), output_dir=output, working_dir=working,
        **config_options,
    )
    metadata = {"font_name": "Arial Regular", "ascent": 0.9, "descent": -0.2, "encoding_length": 2}
    monkeypatch.setitem(embedding_assets_metadata.EMBEDDING_FONT_METADATA, "test", metadata)
    monkeypatch.setattr(high_level, "create_document_run_context", lambda cfg: create_context(cfg, target_font))
    monkeypatch.setattr(high_level, "LayoutService", lambda *_args: Layout())
    monkeypatch.setattr(high_level, "WriterFileService", LocalWriter)
    connect = socket.socket.connect

    def offline_connect(sock, address):
        if isinstance(address, tuple) and address[0] in ("127.0.0.1", "::1"):
            return connect(sock, address)
        pytest.fail("network access forbidden")

    monkeypatch.setattr(socket.socket, "connect", offline_connect)

    async def run():
        return [event async for event in high_level.async_translate(config)]

    return asyncio.run(run()), translator, config


@pytest.mark.parametrize("mode", ["off", "provider_failure", "success"])
def test_async_production_baseline_and_enhancement(tmp_path, monkeypatch, mode):
    events, translator, _config = run_async_production(tmp_path, monkeypatch, mode)
    assert events[-1]["type"] == "finish", events[-1]
    result = events[-1]["translate_result"]
    with pymupdf.open(result.mono_pdf_path) as pdf:
        assert len(pdf) == 2
        text = compact("".join(page.get_text() for page in pdf))
    assert translator.baseline_requests
    if mode == "success":
        assert TRANSLATIONS[SENTENCE] in text
        report = json.loads(result.cross_boundary_report_path.read_text(encoding="utf-8"))
        assert report["candidate_state"] == "applied"
        assert report["applied_groups"] == 1
    else:
        assert TRANSLATIONS[LEFT] in text and TRANSLATIONS[RIGHT] in text
        if mode == "provider_failure":
            report = json.loads(result.cross_boundary_report_path.read_text(encoding="utf-8"))
            assert report["status"] == "needs_review"
            assert report["applied_groups"] == 0


def test_async_baseline_error_is_terminal(tmp_path, monkeypatch):
    events, translator, config = run_async_production(tmp_path, monkeypatch, "baseline_failure")
    assert events[-1]["type"] == "error"
    assert isinstance(events[-1]["error"], ConnectionError)
    assert translator.baseline_requests and not translator.boundary_requests
    assert not list(Path(config.output_dir).glob("*.pdf"))


def test_rejected_enhancement_keeps_default_translation_requests_and_output(tmp_path, monkeypatch):
    observed = []
    for mode in ("off", "provider_failure"):
        directory = tmp_path / mode
        directory.mkdir()
        with monkeypatch.context() as scoped:
            events, translator, _config = run_async_production(directory, scoped, mode)
        assert events[-1]["type"] == "finish", events[-1]
        result = events[-1]["translate_result"]
        with pymupdf.open(result.mono_pdf_path) as pdf:
            text = compact("".join(page.get_text() for page in pdf))
        assert TRANSLATIONS[LEFT] in text and TRANSLATIONS[RIGHT] in text
        observed.append((translator.baseline_requests, text))
    assert observed[0] == observed[1]


@pytest.mark.parametrize("auto,error", [
    (False, RuntimeError("term probe must not run")),
    (True, RuntimeError("optional term probe failed")),
    (True, asyncio.CancelledError()),
    (True, concurrent.futures.CancelledError()),
])
def test_async_term_probe_is_optional_and_cancellation_propagates(tmp_path, monkeypatch, auto, error):
    term = object()
    calls = []
    original = high_level.TranslatorProbeService

    class Probe(original):
        def probe(self):
            if self.translator is term:
                calls.append("term")
                raise error
            return super().probe()

    monkeypatch.setattr(high_level, "TranslatorProbeService", Probe)
    events, translator, config = run_async_production(
        tmp_path, monkeypatch, "provider_failure", auto_extract_glossary=auto,
        term_extraction_translator=term,
    )
    assert calls == (["term"] if auto else [])
    if auto and not isinstance(error, RuntimeError):
        assert events[-1]["type"] == "error"
        expected = asyncio.CancelledError if isinstance(error, concurrent.futures.CancelledError) else type(error)
        assert isinstance(events[-1]["error"], expected)
        assert not translator.baseline_requests
        assert not list(Path(config.output_dir).glob("*.pdf"))
    else:
        assert events[-1]["type"] == "finish"
        assert translator.baseline_requests


@pytest.mark.parametrize("mode", ["success", "provider_failure", "first_success"])
def test_async_split_keeps_translated_baseline_per_part(tmp_path, monkeypatch, mode):
    events, _translator, _config = run_async_production(tmp_path, monkeypatch, mode, split=True)
    assert events[-1]["type"] == "finish", events[-1]
    result = events[-1]["translate_result"]
    with pymupdf.open(result.mono_pdf_path) as pdf:
        assert len(pdf) == 4
        first = compact("".join(page.get_text() for page in pdf[:2]))
        second = compact("".join(page.get_text() for page in pdf[2:]))
    if mode in ("success", "first_success"):
        assert TRANSLATIONS[SENTENCE] in first
    else:
        assert TRANSLATIONS[LEFT] in first and TRANSLATIONS[RIGHT] in first
    if mode == "success":
        assert TRANSLATIONS[SENTENCE] in second
    else:
        assert TRANSLATIONS[LEFT] in second and TRANSLATIONS[RIGHT] in second
    report = json.loads(result.cross_boundary_report_path.read_text(encoding="utf-8"))
    assert report["applied_groups"] == {"success": 2, "provider_failure": 0, "first_success": 1}[mode]


def test_async_both_watermark_variants_publish_all_candidates(tmp_path, monkeypatch):
    events, _translator, _config = run_async_production(
        tmp_path, monkeypatch, "success", no_dual=False,
        watermark_output_mode=WatermarkOutputMode.Both,
    )
    assert events[-1]["type"] == "finish", events[-1]
    result = events[-1]["translate_result"]
    paths = {result.mono_pdf_path, result.dual_pdf_path, result.no_watermark_mono_pdf_path, result.no_watermark_dual_pdf_path}
    assert len(paths) == 4
    for path in paths:
        with pymupdf.open(path) as pdf:
            text = "".join(page.get_text() for page in pdf)
        translated = "".join(character for character in text
                             if "\u4e00" <= character <= "\u9fff" or character in "。，")
        assert TRANSLATIONS[SENTENCE] in translated


def test_async_non_llm_keeps_ordinary_translation(tmp_path, monkeypatch):
    class NonLLM(OfflineTranslator):
        def do_llm_translate(self, text, rate_limit_params=None):
            raise NotImplementedError()

        def translate(self, text, rate_limit_params=None):
            self.baseline_requests.append(text)
            for source, translated in TRANSLATIONS.items():
                text = text.replace(source, translated)
            return text

    events, translator, _config = run_async_production(
        tmp_path, monkeypatch, "provider_failure", translator=NonLLM("provider_failure"),
    )
    assert events[-1]["type"] == "finish", events[-1]
    result = events[-1]["translate_result"]
    with pymupdf.open(result.mono_pdf_path) as pdf:
        text = compact("".join(page.get_text() for page in pdf))
    assert translator.baseline_requests and not translator.boundary_requests
    assert TRANSLATIONS[LEFT] in text and TRANSLATIONS[RIGHT] in text
    report = json.loads(result.cross_boundary_report_path.read_text(encoding="utf-8"))
    assert report["candidate_state"] == "not_supported"


@pytest.mark.parametrize("error", [
    ValueError("candidate invalid"),
    OSError("candidate IO failed"),
    asyncio.CancelledError(),
    concurrent.futures.CancelledError(),
])
def test_async_candidate_postprocessing_error_classification(tmp_path, monkeypatch, error):
    postprocess = high_level._postprocess_outputs

    def fail_candidate(result, config):
        if ".boundary-candidate-" in str(result.mono_pdf_path):
            raise error
        return postprocess(result, config)

    monkeypatch.setattr(high_level, "_postprocess_outputs", fail_candidate)
    events, _translator, config = run_async_production(tmp_path, monkeypatch, "success")
    if isinstance(error, ValueError):
        assert events[-1]["type"] == "finish", events[-1]
        result = events[-1]["translate_result"]
        report = json.loads(result.cross_boundary_report_path.read_text(encoding="utf-8"))
        assert report["candidate_state"] == "fallback"
        assert report["applied_groups"] == 0
        path = result.mono_pdf_path
    else:
        assert events[-1]["type"] == "error"
        expected = asyncio.CancelledError if isinstance(error, concurrent.futures.CancelledError) else type(error)
        assert isinstance(events[-1]["error"], expected)
        path = next(Path(config.output_dir).glob("*.mono.pdf"))
    with pymupdf.open(path) as pdf:
        text = compact("".join(page.get_text() for page in pdf))
    assert TRANSLATIONS[LEFT] in text and TRANSLATIONS[RIGHT] in text
    assert TRANSLATIONS[SENTENCE] not in text


def test_progress_end_cancellation_keeps_document_and_tracking(tmp_path):
    from test_cross_page_llm_direct_atomicity import DirectApplicationService
    from test_cross_page_llm_direct_atomicity import Monitor
    from test_cross_page_llm_direct_atomicity import make_direct_document
    from test_cross_page_llm_direct_atomicity import run_bridge

    document = make_direct_document()
    before = document.parser_artifact_hash()
    tracking = tmp_path / "translate_tracking.json"
    tracking.write_bytes(b"prior tracking")
    flag = native.CancelFlag()
    with pytest.raises(asyncio.CancelledError):
        run_bridge(document, tmp_path, DirectApplicationService(), flag, Monitor(flag.cancel), False)
    assert document.parser_artifact_hash() == before
    assert tracking.read_bytes() == b"prior tracking"
    assert not list(tmp_path.glob("translate_tracking.json.*.tmp"))


def test_async_report_reset_failure_preserves_translated_baseline(tmp_path, monkeypatch):
    original_unlink = Path.unlink

    def fail_report_reset(path, *args, **kwargs):
        if path.name == "cross_boundary_report.json":
            raise OSError("injected report reset failure")
        return original_unlink(path, *args, **kwargs)

    monkeypatch.setattr(Path, "unlink", fail_report_reset)
    events, translator, _config = run_async_production(tmp_path, monkeypatch, "provider_failure")
    assert events[-1]["type"] == "finish", events[-1]
    with pymupdf.open(events[-1]["translate_result"].mono_pdf_path) as pdf:
        text = compact("".join(page.get_text() for page in pdf))
    assert translator.baseline_requests
    assert TRANSLATIONS[LEFT] in text and TRANSLATIONS[RIGHT] in text


def test_candidate_requires_every_baseline_output(tmp_path):
    baseline = TranslateResult(tmp_path / "mono.pdf", tmp_path / "dual.pdf")
    report = {"candidate_state": "written", "candidate_outputs": {"mono": str(tmp_path / "candidate.pdf")}}
    with pytest.raises(ValueError, match="missing dual"):
        high_level._candidate_result(baseline, report)


def test_candidate_cannot_alias_baseline(tmp_path):
    baseline = TranslateResult(tmp_path / "mono.pdf", None)
    report = {"candidate_state": "written", "candidate_outputs": {"mono": str(baseline.mono_pdf_path)}}
    with pytest.raises(ValueError, match="aliases"):
        high_level._candidate_result(baseline, report)


def test_report_reset_failure_does_not_reuse_stale_report(tmp_path, monkeypatch):
    report_path = tmp_path / "cross_boundary_report.json"
    report_path.write_text(json.dumps({
        "version": 2, "status": "complete", "stage": "translation",
        "decisions": [], "unresolved": [], "candidate_state": "written",
        "candidate_outputs": {"mono": "stale.pdf"},
    }), encoding="utf-8")
    original_unlink = Path.unlink

    def fail_unlink(path, *args, **kwargs):
        if path == report_path:
            raise OSError("injected report reset error")
        return original_unlink(path, *args, **kwargs)

    monkeypatch.setattr(Path, "unlink", fail_unlink)
    config = SimpleNamespace(get_working_file_path=lambda _name: report_path)
    assert high_level._reset_boundary_report(config) == report_path
    report = high_level._load_part_boundary_report(config)
    assert report["candidate_state"] == "unknown"
    assert report["status"] == "needs_review"


@pytest.mark.parametrize("cancel", [False, True])
def test_publish_cleanup_error_does_not_mask_outcome(tmp_path, monkeypatch, cancel):
    baseline = TranslateResult(tmp_path / "mono.pdf", None)
    candidate = TranslateResult(tmp_path / "candidate.pdf", None)
    baseline.mono_pdf_path.write_bytes(b"baseline")
    candidate.mono_pdf_path.write_bytes(b"candidate")
    original_unlink = Path.unlink

    def fail_backup_unlink(path, *args, **kwargs):
        if ".baseline-" in path.name:
            raise OSError("injected cleanup failure")
        return original_unlink(path, *args, **kwargs)

    checks = 0

    def check():
        nonlocal checks
        checks += 1
        if cancel and checks == 3:
            raise asyncio.CancelledError()

    monkeypatch.setattr(Path, "unlink", fail_backup_unlink)
    monitor = SimpleNamespace(raise_if_cancelled=check)
    if cancel:
        with pytest.raises(asyncio.CancelledError):
            high_level._publish_candidate_outputs(monitor, baseline, candidate)
        assert baseline.mono_pdf_path.read_bytes() == b"baseline"
    else:
        high_level._publish_candidate_outputs(monitor, baseline, candidate)
        assert baseline.mono_pdf_path.read_bytes() == b"candidate"


def test_publish_rolls_back_when_second_replace_fails(tmp_path, monkeypatch):
    baseline = TranslateResult(tmp_path / "mono.pdf", tmp_path / "dual.pdf")
    candidate = TranslateResult(tmp_path / "candidate-mono.pdf", tmp_path / "candidate-dual.pdf")
    for name, content in ((baseline.mono_pdf_path, b"baseline mono"), (baseline.dual_pdf_path, b"baseline dual"),
                          (candidate.mono_pdf_path, b"candidate mono"), (candidate.dual_pdf_path, b"candidate dual")):
        name.write_bytes(content)
    replace = os.replace
    attempts = []

    def fail_second(source, target):
        if ".candidate-" in str(source):
            attempts.append(target)
            if len(attempts) == 2:
                raise OSError("injected publish failure")
        return replace(source, target)

    monkeypatch.setattr(os, "replace", fail_second)
    with pytest.raises(OSError, match="injected publish failure"):
        high_level._publish_candidate_outputs(SimpleNamespace(raise_if_cancelled=lambda: None), baseline, candidate)
    assert baseline.mono_pdf_path.read_bytes() == b"baseline mono"
    assert baseline.dual_pdf_path.read_bytes() == b"baseline dual"


def test_cancel_during_publish_restores_baseline(tmp_path):
    baseline = TranslateResult(tmp_path / "mono.pdf", tmp_path / "dual.pdf")
    candidate = TranslateResult(tmp_path / "candidate-mono.pdf", tmp_path / "candidate-dual.pdf")
    for name, content in ((baseline.mono_pdf_path, b"baseline mono"), (baseline.dual_pdf_path, b"baseline dual"),
                          (candidate.mono_pdf_path, b"candidate mono"), (candidate.dual_pdf_path, b"candidate dual")):
        name.write_bytes(content)
    checks = 0

    def cancel():
        nonlocal checks
        checks += 1
        if checks == 3:
            raise asyncio.CancelledError()

    with pytest.raises(asyncio.CancelledError):
        high_level._publish_candidate_outputs(SimpleNamespace(raise_if_cancelled=cancel), baseline, candidate)
    assert baseline.mono_pdf_path.read_bytes() == b"baseline mono"
    assert baseline.dual_pdf_path.read_bytes() == b"baseline dual"


@pytest.mark.parametrize("error", [OSError("toc write failed"), concurrent.futures.CancelledError(), asyncio.CancelledError()])
def test_postprocess_toc_propagates_io_and_cancellation(tmp_path, monkeypatch, error):
    monkeypatch.setattr(high_level, "fix_cmap", lambda *_args: None)
    monkeypatch.setattr(high_level, "add_metadata", lambda *_args: None)

    def fail_toc(*_args):
        raise error

    monkeypatch.setattr(high_level, "migrate_toc", fail_toc)
    config = SimpleNamespace(input_file=tmp_path / "source.pdf", deterministic_output=False)
    with pytest.raises(type(error)) as raised:
        high_level._postprocess_outputs(SimpleNamespace(), config)
    assert raised.value is error


def test_postprocess_toc_non_io_error_remains_optional(tmp_path, monkeypatch):
    monkeypatch.setattr(high_level, "fix_cmap", lambda *_args: None)
    monkeypatch.setattr(high_level, "add_metadata", lambda *_args: None)

    def fail_toc(*_args):
        raise ValueError("invalid optional toc")

    monkeypatch.setattr(high_level, "migrate_toc", fail_toc)
    config = SimpleNamespace(input_file=tmp_path / "source.pdf", deterministic_output=False)
    high_level._postprocess_outputs(SimpleNamespace(), config)


@pytest.mark.parametrize("cancel", [False, True])
@pytest.mark.parametrize("has_report", [False, True])
def test_publish_rollback_failure_exposes_recovery_state(tmp_path, monkeypatch, cancel, has_report):
    baseline = TranslateResult(tmp_path / "mono.pdf", tmp_path / "dual.pdf")
    candidate = TranslateResult(tmp_path / "candidate-mono.pdf", tmp_path / "candidate-dual.pdf")
    for path, content in ((baseline.mono_pdf_path, b"baseline mono"), (baseline.dual_pdf_path, b"baseline dual"),
                          (candidate.mono_pdf_path, b"candidate mono"), (candidate.dual_pdf_path, b"candidate dual")):
        path.write_bytes(content)
    original_error = asyncio.CancelledError() if cancel else OSError("injected publish failure")
    restore_error = OSError("injected restoration failure")
    replace = os.replace

    def fail_restore(source, target):
        if ".baseline-" in str(source):
            raise restore_error
        if not cancel and ".candidate-" in str(source) and Path(target) == baseline.dual_pdf_path:
            raise original_error
        return replace(source, target)

    checks = 0

    def check_cancel():
        nonlocal checks
        checks += 1
        if cancel and checks == 3:
            raise original_error

    monkeypatch.setattr(os, "replace", fail_restore)
    with pytest.raises(OSError, match="baseline output restoration") as raised:
        high_level._publish_candidate_outputs(SimpleNamespace(raise_if_cancelled=check_cancel), baseline, candidate)
    error = raised.value
    assert isinstance(error, high_level.CandidateOutputRollbackError)
    assert error.original_error is original_error
    assert error.__cause__ is original_error
    assert len(error.restore_failures) == 1
    target, backup, failure = error.restore_failures[0]
    assert target == baseline.mono_pdf_path
    assert backup.read_bytes() == b"baseline mono"
    assert failure is restore_error
    assert baseline.mono_pdf_path.read_bytes() == b"candidate mono"
    assert baseline.dual_pdf_path.read_bytes() == b"baseline dual"
    source_report = tmp_path / "work-report.json"
    output_report = tmp_path / "output-report.json"
    if has_report:
        source_report.write_text(json.dumps({
            "version": 2, "status": "complete", "stage": "translation", "candidate_state": "written",
            "decisions": [{"kind": "page", "result": "prepared"}], "unresolved": [],
            "prepared_groups": [{"group": "g1", "locations": [{"page": 0, "paragraph": 0}]}],
        }), encoding="utf-8")
    config = SimpleNamespace(input_file=tmp_path / "source.pdf", lang_out="zh",
                             get_working_file_path=lambda _name: source_report,
                             get_output_file_path=lambda _name: output_report)
    assert high_level._persist_cross_boundary_report(config, error=error) is has_report
    report = json.loads(output_report.read_text(encoding="utf-8"))
    assert report["status"] == "failed"
    assert report["candidate_state"] == "rollback_failed"
    assert "candidate was not published" not in json.dumps(report)
    recovery = report["publication_failure"]
    assert recovery["original_error_type"] == type(original_error).__name__
    assert recovery["restore_failures"][0]["target"] == str(target)
    assert recovery["restore_failures"][0]["backup"] == str(backup)
    assert recovery["restore_failures"][0]["error_type"] == "OSError"
    if has_report:
        assert report["decisions"][0]["result"] == "unknown"


def review_path(pdf):
    return pdf.with_suffix(".pdf.reference-review.json")


def reviewed_pdf(directory, label, *, review=True):
    from babeldoc.reference_review import write_review

    path = directory / f"{label}.pdf"
    with pymupdf.open() as document:
        document.new_page(width=400, height=200).insert_text((30, 70), label)
        document.save(path)
    if review:
        row = {"id": label, "page": 0, "source": label, "box": [20, 110, 380, 150]}
        write_review(path, SimpleNamespace(reference_review_records={label: row}), None, [])
    return path


def assert_review(pdf, labels):
    report = json.loads(review_path(pdf).read_bytes())
    assert report["output_sha256"] == hashlib.sha256(pdf.read_bytes()).hexdigest()
    assert [row["source"] for row in report["references"]] == labels
    return report


class MergeConfig(SimpleNamespace):
    def get_output_file_path(self, name):
        return self.output_dir / name


class TestCandidatePublication:
    @pytest.mark.parametrize("kind", ["mono", "dual"])
    @pytest.mark.parametrize("old_review", [False, True])
    def test_publish_bound_review_once_per_target(self, tmp_path, monkeypatch, kind, old_review):
        target = reviewed_pdf(tmp_path, "baseline", review=old_review)
        source = reviewed_pdf(tmp_path, "candidate")
        baseline = TranslateResult(None, None)
        candidate = TranslateResult(None, None)
        for prefix in ("", "no_watermark_"):
            setattr(baseline, f"{prefix}{kind}_pdf_path", target)
            setattr(candidate, f"{prefix}{kind}_pdf_path", source)

        writes = []
        replace, link = os.replace, os.link

        def record(operation):
            def write(src, dst):
                writes.append(Path(dst))
                return operation(src, dst)
            return write

        monkeypatch.setattr(os, "replace", record(replace))
        monkeypatch.setattr(os, "link", record(link))
        high_level._publish_candidate_outputs(SimpleNamespace(raise_if_cancelled=lambda: None), baseline, candidate)
        assert writes == [target, review_path(target)]
        assert target.read_bytes() == source.read_bytes()
        assert review_path(target).read_bytes() == review_path(source).read_bytes()
        assert_review(target, ["candidate"])

    @pytest.mark.parametrize("cancel", [False, True])
    def test_missing_review_removes_old_report_before_pdf(self, tmp_path, monkeypatch, cancel):
        target = reviewed_pdf(tmp_path, "old")
        source = reviewed_pdf(tmp_path, "new", review=False)
        old = target.read_bytes(), review_path(target).read_bytes()
        replace = os.replace

        def checked_replace(src, dst):
            if Path(dst) == target and ".candidate-" in Path(src).name:
                assert not review_path(target).exists()
            return replace(src, dst)

        def check():
            if cancel and target.read_bytes() == source.read_bytes():
                raise asyncio.CancelledError

        monkeypatch.setattr(os, "replace", checked_replace)
        args = SimpleNamespace(raise_if_cancelled=check), TranslateResult(target, None), TranslateResult(source, None)
        if cancel:
            with pytest.raises(asyncio.CancelledError):
                high_level._publish_candidate_outputs(*args)
            assert (target.read_bytes(), review_path(target).read_bytes()) == old
        else:
            high_level._publish_candidate_outputs(*args)
            assert target.read_bytes() == source.read_bytes()
            assert not review_path(target).exists()

    @pytest.mark.parametrize("old_review", [False, True])
    @pytest.mark.parametrize("cancel", [False, True])
    def test_undo_in_reverse_order(self, tmp_path, monkeypatch, old_review, cancel):
        mono = reviewed_pdf(tmp_path, "old mono", review=old_review)
        dual = reviewed_pdf(tmp_path, "old dual")
        baseline = TranslateResult(mono, dual)
        candidate = TranslateResult(reviewed_pdf(tmp_path, "new mono"), reviewed_pdf(tmp_path, "new dual"))
        original = {p: p.read_bytes() for p in tmp_path.iterdir()}
        replace, unlink = os.replace, Path.unlink
        restored = []

        def fail_last_review(src, dst):
            if ".baseline-" in Path(src).name:
                restored.append(Path(dst))
            elif Path(dst) == review_path(dual) and not cancel:
                raise OSError("review replacement failed")
            return replace(src, dst)

        def remove(path, *args, **kwargs):
            if path == review_path(mono):
                restored.append(path)
            return unlink(path, *args, **kwargs)

        def check():
            if cancel and dual.read_bytes() == candidate.dual_pdf_path.read_bytes():
                raise asyncio.CancelledError

        monkeypatch.setattr(os, "replace", fail_last_review)
        monkeypatch.setattr(Path, "unlink", remove)
        with pytest.raises(asyncio.CancelledError if cancel else OSError):
            high_level._publish_candidate_outputs(SimpleNamespace(raise_if_cancelled=check), baseline, candidate)
        assert restored == [dual, review_path(mono), mono]
        assert {p: p.read_bytes() for p in tmp_path.iterdir()} == original

    def test_restore_failure_retains_original_review(self, tmp_path, monkeypatch):
        target = reviewed_pdf(tmp_path, "baseline")
        source = reviewed_pdf(tmp_path, "candidate")
        old_pdf, old_review = target.read_bytes(), review_path(target).read_bytes()
        replace = os.replace

        def fail_restore(src, dst):
            if ".baseline-" in Path(src).name and Path(dst) == review_path(target):
                raise OSError("cannot restore review")
            return replace(src, dst)

        def check():
            if review_path(target).read_bytes() != old_review:
                raise asyncio.CancelledError

        monkeypatch.setattr(os, "replace", fail_restore)
        with pytest.raises(high_level.CandidateOutputRollbackError) as caught:
            high_level._publish_candidate_outputs(
                SimpleNamespace(raise_if_cancelled=check), TranslateResult(target, None), TranslateResult(source, None)
            )
        (path, backup, failure), = caught.value.restore_failures
        assert path == review_path(target) and backup.read_bytes() == old_review
        assert str(backup) in str(caught.value) and str(failure) == "cannot restore review"
        assert isinstance(caught.value.original_error, asyncio.CancelledError)
        assert target.read_bytes() == old_pdf

    @pytest.mark.parametrize("problem", ["stale", "malformed", "unsafe", "alias"])
    def test_invalid_candidate_rejected_before_any_write(self, tmp_path, monkeypatch, problem):
        target = reviewed_pdf(tmp_path, "baseline")
        source = reviewed_pdf(tmp_path, "candidate")
        baseline, candidate = TranslateResult(target, None), TranslateResult(source, None)
        if problem == "stale":
            review_path(source).write_bytes(review_path(target).read_bytes())
        elif problem == "malformed":
            review_path(source).write_text("{}", encoding="utf-8")
        elif problem == "unsafe":
            resolve = Path.resolve

            def redirect(path, *args, **kwargs):
                if path == review_path(source):
                    return tmp_path.parent / path.name
                return resolve(path, *args, **kwargs)
            monkeypatch.setattr(Path, "resolve", redirect)
        else:
            candidate.no_watermark_mono_pdf_path = reviewed_pdf(tmp_path, "conflicting")
        original = {p: p.read_bytes() for p in tmp_path.iterdir()}
        monkeypatch.setattr(os, "replace", lambda *_: pytest.fail("unexpected replacement"))
        with pytest.raises(ValueError):
            high_level._publish_candidate_outputs(SimpleNamespace(raise_if_cancelled=lambda: None), baseline, candidate)
        assert {p: p.read_bytes() for p in tmp_path.iterdir()} == original

    @pytest.mark.parametrize("split", [False, True])
    def test_both_variants_preserve_candidate_records(self, tmp_path, monkeypatch, split):
        baseline = TranslateResult(reviewed_pdf(tmp_path, "original"), None)
        baseline.no_watermark_mono_pdf_path = reviewed_pdf(tmp_path, "original plain")
        source = reviewed_pdf(tmp_path, "replacement")
        report = {"candidate_state": "written", "candidate_outputs": {"mono": str(source)}}
        expected = ["replacement"]
        if split:
            config = MergeConfig(input_file="paper.pdf", working_dir=tmp_path, lang_out="en", debug=False,
                                 no_mono=False, no_dual=True, watermark_output_mode=WatermarkOutputMode.Both)
            parts = {0: baseline, 1: TranslateResult(reviewed_pdf(tmp_path, "unchanged"), None)}
            monkeypatch.setattr(high_level.PDFCreater, "subset_fonts_in_subprocess", lambda pdf, *_a, **_k: pdf)
            monkeypatch.setattr(high_level.PDFCreater, "save_pdf_with_timeout", lambda pdf, path, **_k: pdf.save(path))
            candidate = high_level._merge_candidate_parts(config, parts, [(0, 0, report), (1, 1, {})])
            assert candidate.mono_pdf_path.parent == tmp_path / "boundary-candidate-merge"
            expected.append("unchanged")
        else:
            candidate = high_level._candidate_result(baseline, report)
        high_level._publish_candidate_outputs(SimpleNamespace(raise_if_cancelled=lambda: None), baseline, candidate)
        for path in (baseline.mono_pdf_path, baseline.no_watermark_mono_pdf_path):
            review = assert_review(path, expected)
            if split:
                assert [row["output_page"] for row in review["references"]] == [1, 2]

    @pytest.mark.parametrize("split", [False, True])
    def test_later_output_failure_removes_new_pairs(self, tmp_path, monkeypatch, split):
        mono = reviewed_pdf(tmp_path, "sample.no_watermark.en.mono")
        dual = reviewed_pdf(tmp_path, "sample.no_watermark.en.dual")
        result = TranslateResult(mono, dual)
        config = MergeConfig(input_file="sample.pdf", output_dir=tmp_path, lang_out="en", debug=False,
                             no_mono=False, no_dual=False, watermark_output_mode=WatermarkOutputMode.Both,
                             save_auto_extracted_glossary=False)
        original = {p: p.read_bytes() for p in tmp_path.iterdir()}
        link = os.link

        def fail_dual(src, dst):
            if Path(dst).name == "sample.en.dual.pdf":
                raise OSError("dual publication failed")
            return link(src, dst)

        monkeypatch.setattr(os, "link", fail_dual)
        with pytest.raises(OSError, match="dual publication failed"):
            if split:
                config.watermark_output_mode = WatermarkOutputMode.Watermarked
                monkeypatch.setattr(high_level.PDFCreater, "subset_fonts_in_subprocess", lambda pdf, *_a, **_k: pdf)
                monkeypatch.setattr(high_level.PDFCreater, "save_pdf_with_timeout", lambda pdf, path, **_k: pdf.save(path))
                high_level.ResultMerger(config).merge_results({0: result})
            else:
                high_level._copy_both_mode_outputs(result, config)
        assert result.mono_pdf_path == mono and result.dual_pdf_path == dual
        assert {p: p.read_bytes() for p in tmp_path.iterdir()} == original


    def test_split_rejects_stale_candidate_before_merge(self, tmp_path):
        target = reviewed_pdf(tmp_path, "original")
        source = reviewed_pdf(tmp_path, "replacement")
        review_path(source).write_bytes(review_path(target).read_bytes())
        report = {"candidate_state": "written", "candidate_outputs": {"mono": str(source)}}
        with pytest.raises(ValueError, match="does not match"):
            high_level._merge_candidate_parts(
                SimpleNamespace(working_dir=tmp_path), {0: TranslateResult(target, None)}, [(0, 0, report)]
            )
        assert not (tmp_path / "boundary-candidate-merge").exists()
        assert_review(target, ["original"])

    def test_report_cleanup_failure_does_not_lose_published_pair(self, tmp_path, monkeypatch):
        source = reviewed_pdf(tmp_path, "sample.no_watermark.en.mono")
        result = TranslateResult(source, None)
        unlink = Path.unlink

        def fail_cleanup(path, *args, **kwargs):
            if path.name.endswith(".writing"):
                raise OSError("temporary file is busy")
            return unlink(path, *args, **kwargs)

        monkeypatch.setattr(Path, "unlink", fail_cleanup)
        config = SimpleNamespace(watermark_output_mode=WatermarkOutputMode.Both, lang_out="en")
        high_level._copy_both_mode_outputs(result, config)
        assert result.mono_pdf_path == tmp_path / "sample.en.mono.pdf"
        assert_review(result.mono_pdf_path, ["sample.no_watermark.en.mono"])
