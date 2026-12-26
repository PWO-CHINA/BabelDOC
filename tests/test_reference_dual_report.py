from types import SimpleNamespace

import babeldoc.reference_review as reference_review
import pytest
from babeldoc.rust_writer_service import WriterFileService


class FakeDocument:
    is_closed = False

    def __init__(self, count=4):
        self.count = count
        self.deleted = None

    def __len__(self):
        return self.count

    def delete_pages(self, pages):
        self.deleted = sorted(pages)

    def close(self):
        self.is_closed = True


@pytest.mark.parametrize("mode,first", [
    ("alternating", True),
    ("alternating", False),
    ("side_by_side", True),
    ("side_by_side", False),
])
def test_dual_save_calls_review_with_mode_and_selection(monkeypatch, tmp_path, mode, first):
    config = SimpleNamespace(input_file="synthetic.pdf")
    service = WriterFileService(config, None, "synthetic.pdf")
    service.original = FakeDocument()
    service.translated = FakeDocument()
    calls = []
    dual = FakeDocument()

    def alternate(original, translated, options):
        assert original is service.original and translated is service.translated
        assert options.dual_translate_first is first
        return dual

    def side_by_side(original, translated, path, options):
        assert path == "temporary.pdf"
        return alternate(original, translated, options)

    monkeypatch.setattr(service.creator, "create_alternating_pages_dual_pdf", alternate)
    monkeypatch.setattr(service.creator, "create_side_by_side_dual_pdf", side_by_side)
    def save(pdf, path, _config, **kwargs):
        calls.append(("save", pdf, path, kwargs["tag"]))
        path.write_bytes(b"synthetic pdf")
    monkeypatch.setattr(service.creator, "save_pdf_with_timeout", save)
    monkeypatch.setattr(reference_review, "write_dual_review", lambda *args: calls.append(("review", *args)), raising=False)
    service.keep_translated([3, 1])
    service.reference_link_findings = [{"status": "synthetic"}]
    if mode == "alternating":
        service.make_alternating(first)
    else:
        service.make_side_by_side(first, "temporary.pdf")
    path = tmp_path / "dual.pdf"
    service.save_dual(path, 1, True)
    temporary = calls[0][2]
    assert calls[0] == ("save", dual, temporary, "dual")
    assert temporary.name == "output.pdf"
    assert temporary.parent.parent == path.parent and temporary.parent.name.startswith(path.name + ".writing.")
    assert not temporary.parent.exists() and path.read_bytes() == b"synthetic pdf"
    assert calls[1:] == [("review", path, config, [1, 3], service.reference_link_findings, mode, first)]
    service.close()


def test_save_without_mode_fails_before_saving(monkeypatch, tmp_path):
    service = WriterFileService(SimpleNamespace(input_file="synthetic.pdf"), None, "synthetic.pdf")
    monkeypatch.setattr(service.creator, "save_pdf_with_timeout", lambda *_args, **_kwargs: pytest.fail("save must not run"))
    with pytest.raises(RuntimeError, match="output mode"):
        service.save_dual(tmp_path / "dual.pdf", 0, False)


def test_failed_rebuild_clears_old_mode(monkeypatch, tmp_path):
    service = WriterFileService(SimpleNamespace(input_file="synthetic.pdf"), None, "synthetic.pdf")
    monkeypatch.setattr(service.creator, "create_alternating_pages_dual_pdf", lambda *_args: FakeDocument())
    service.make_alternating(False)

    def fail(*_args):
        raise ValueError("synthetic failure")

    monkeypatch.setattr(service.creator, "create_side_by_side_dual_pdf", fail)
    with pytest.raises(ValueError, match="synthetic failure"):
        service.make_side_by_side(True, "temporary.pdf")
    with pytest.raises(RuntimeError, match="output mode"):
        service.save_dual(tmp_path / "dual.pdf", 0, False)
    service.close()


def test_side_by_side_findings_reach_report_without_sensitive_fields(monkeypatch, tmp_path):
    service = WriterFileService(SimpleNamespace(input_file="synthetic.pdf"), None, "synthetic.pdf")
    service.original = FakeDocument(count=2)
    service.translated = FakeDocument(count=2)
    service.reference_selected_pages = [3, 8]
    service.reference_link_findings = [{"kind": "unmapped_doi_link", "page": 2}]
    def create(*_args):
        service.creator.side_by_side_link_findings = [
            {"kind": "ignored", "page": 2, "count": 3, "uri": "https://secret.invalid/"},
        ]
        return FakeDocument(count=2)
    monkeypatch.setattr(service.creator, "create_side_by_side_dual_pdf", create)
    service.make_side_by_side(False, "unused.pdf")
    assert service.dual_link_findings == [{"kind": "side_by_side_links_unmapped", "page": 2, "count": 3}]
    monkeypatch.setattr(service.creator, "save_pdf_with_timeout", lambda _pdf, output, _config, **_kwargs: output.write_bytes(b"pdf"))
    captured = []
    monkeypatch.setattr(reference_review, "write_dual_review", lambda *args: captured.append(args))
    service.save_dual(tmp_path / "dual.pdf", 0, False)
    assert captured[0][3] == [
        {"kind": "unmapped_doi_link", "page": 2},
        {"kind": "side_by_side_links_unmapped", "page": 2, "count": 3},
    ]
    assert "secret.invalid" not in repr(captured)
    service.close()


def test_selected_pages_remap_link_findings_to_output_order():
    service = WriterFileService(SimpleNamespace(input_file="synthetic.pdf"), None, "synthetic.pdf")
    service.translated = FakeDocument(count=5)
    service.reference_link_findings = [
        {"kind": "unmapped_doi_link", "page": 2},
        {"kind": "unmapped_doi_link", "page": 3},
        {"kind": "unmapped_medline_link", "page": 5},
        {"kind": "unverified_dual_link_mapping"},
    ]
    service.keep_translated([4, 1])
    assert service.reference_selected_pages == [1, 4]
    assert service.reference_link_findings == [
        {"kind": "unmapped_doi_link", "page": 1},
        {"kind": "unmapped_medline_link", "page": 2},
        {"kind": "unverified_dual_link_mapping"},
    ]


def test_failed_media_box_restore_does_not_realign_links(monkeypatch):
    # Aligned with crosspage.17 contract: restore_media_box propagates restoration errors directly.
    service = WriterFileService(
        SimpleNamespace(input_file="synthetic.pdf"),
        {12: {"MediaBox": "[0 0 10 10]"}},
        "synthetic.pdf",
    )

    def fail(*_args):
        raise ValueError("synthetic restore failure")

    service.translated = SimpleNamespace(xref_set_key=fail)
    monkeypatch.setattr(reference_review, "realign_links", lambda *_args: pytest.fail("must not realign after failed restore"))
    with pytest.raises(ValueError, match="synthetic restore failure"):
        service.restore_media_box()


def test_link_realign_failure_is_visible_without_failing_the_writer(monkeypatch):
    # Realignment runs when reference records are registered; failures stay visible in findings.
    config = SimpleNamespace(
        input_file="synthetic.pdf",
        reference_review_records={
            (0, "entry1"): {"page": 0, "id": "entry1", "source": "s", "box": [0, 0, 10, 10]}
        },
    )
    service = WriterFileService(config, {}, "synthetic.pdf")

    def fail(*_args):
        raise ValueError("synthetic link failure")

    monkeypatch.setattr(reference_review, "realign_links", fail)
    service.restore_media_box()
    assert service.reference_link_findings == [{"kind": "link_realign_failed"}]


@pytest.mark.parametrize("mode", ["mono", "dual"])
@pytest.mark.parametrize("has_report", [False, True])
def test_existing_pdf_rejects_save_before_pdf_changes(monkeypatch, tmp_path, mode, has_report):
    service = WriterFileService(SimpleNamespace(input_file="synthetic.pdf"), None, "synthetic.pdf")
    service.dual_review_mode, service.dual_review_first = "alternating", True
    path = tmp_path / "output.pdf"
    report = tmp_path / "output.pdf.reference-review.json"
    path.write_bytes(b"old pdf")
    if has_report:
        report.write_text("old report", encoding="utf-8")
    monkeypatch.setattr(service, "_save", lambda *_args: pytest.fail("must not save over PDF"))
    with pytest.raises(FileExistsError, match="Output PDF or reference report already exists"):
        getattr(service, f"save_{mode}")(path, 0, False)
    assert path.read_bytes() == b"old pdf"
    if has_report:
        assert report.read_text(encoding="utf-8") == "old report"
    else:
        assert not report.exists()


@pytest.mark.parametrize("mode", ["mono", "dual"])
def test_report_failure_preserves_successful_pdf(monkeypatch, tmp_path, caplog, mode):
    service = WriterFileService(SimpleNamespace(input_file="synthetic.pdf"), None, "synthetic.pdf")
    service.dual_review_mode, service.dual_review_first = "alternating", True
    path = tmp_path / "output.pdf"
    monkeypatch.setattr(service.creator, "save_pdf_with_timeout", lambda _pdf, output, _config, **_kwargs: output.write_bytes(b"new pdf"))
    def fail(*_args):
        raise OSError("report unavailable")
    monkeypatch.setattr(reference_review, "write_review" if mode == "mono" else "write_dual_review", fail)
    getattr(service, f"save_{mode}")(path, 0, False)
    assert path.read_bytes() == b"new pdf"
    assert "report coverage is unverified" in caplog.text


@pytest.mark.parametrize("mode", ["mono", "dual"])
def test_concurrent_pdf_creation_does_not_get_overwritten(monkeypatch, tmp_path, mode):
    service = WriterFileService(SimpleNamespace(input_file="synthetic.pdf"), None, "synthetic.pdf")
    service.dual_review_mode, service.dual_review_first = "alternating", True
    output = tmp_path / "output.pdf"
    temporary_paths = []

    def save(_pdf, temporary, _config, **_kwargs):
        temporary_paths.append(temporary)
        temporary.write_bytes(b"new pdf")
        output.write_bytes(b"concurrent pdf")

    monkeypatch.setattr(service.creator, "save_pdf_with_timeout", save)
    monkeypatch.setattr(reference_review, "write_review" if mode == "mono" else "write_dual_review",
                        lambda *_args: pytest.fail("report must not run after publication failure"))
    with pytest.raises(FileExistsError):
        getattr(service, f"save_{mode}")(output, 0, False)
    assert output.read_bytes() == b"concurrent pdf"
    assert len(temporary_paths) == 1 and not temporary_paths[0].parent.exists()


@pytest.mark.parametrize("mode", ["mono", "dual"])
def test_empty_pdf_is_not_published(monkeypatch, tmp_path, mode):
    service = WriterFileService(SimpleNamespace(input_file="synthetic.pdf"), None, "synthetic.pdf")
    service.dual_review_mode, service.dual_review_first = "alternating", True
    output = tmp_path / "output.pdf"
    temporary_paths = []

    def save(_pdf, temporary, _config, **_kwargs):
        temporary_paths.append(temporary)
        temporary.write_bytes(b"")

    monkeypatch.setattr(service.creator, "save_pdf_with_timeout", save)
    monkeypatch.setattr(reference_review, "write_review" if mode == "mono" else "write_dual_review",
                        lambda *_args: pytest.fail("report must not run after empty save"))
    with pytest.raises(OSError, match="nonempty file"):
        getattr(service, f"save_{mode}")(output, 0, False)
    assert not output.exists()
    assert len(temporary_paths) == 1 and not temporary_paths[0].parent.exists()
