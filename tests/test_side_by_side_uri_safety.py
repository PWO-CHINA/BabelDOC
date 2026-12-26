from types import SimpleNamespace

import pymupdf
import pytest
from babeldoc.format.pdf.document_il.backend.pdf_creater import PDFCreater


def source(rotation=0, crop=False, height=200, malicious=False, width=200):
    document = pymupdf.open()
    page = document.new_page(width=width, height=height)
    page.insert_text((20, 30), "Synthetic page")
    for top in (40, 70):
        page.insert_link({"kind": pymupdf.LINK_URI, "from": pymupdf.Rect(20, top, 80, top + 10), "uri": "https://example.org/test"})
    page = document.reload_page(page)
    if malicious:
        document.xref_set_key(page.get_links()[0]["xref"], "A/Next", r"<< /S /JavaScript /JS (app.alert\(1\)) >>")
    if crop:
        page.set_cropbox(pymupdf.Rect(10, 10, 190, height - 10))
    page.set_rotation(rotation)
    return document


@pytest.mark.parametrize("first", [False, True])
def test_safe_uri_links_survive_save_on_both_sides(tmp_path, first):
    original, translated = source(), source()
    creator = PDFCreater.__new__(PDFCreater)
    creator.original_pdf_path = "synthetic.pdf"
    dual = creator.create_side_by_side_dual_pdf(original, translated, "unused.pdf", SimpleNamespace(dual_translate_first=first, input_file="synthetic.pdf"))
    path = tmp_path / "dual.pdf"
    dual.save(path)
    with pymupdf.open(path) as reopened:
        links = reopened[0].get_links()
        assert len(links) == 4
        assert sorted(round(link["from"].x0) for link in links) == [20, 20, 220, 220]
        assert all(link["uri"] == "https://example.org/test" for link in links)
    dual.close()
    original.close()
    translated.close()


@pytest.mark.parametrize("first", [False, True])
def test_different_widths_preserve_side_offsets(tmp_path, first):
    original, translated = source(width=200), source(width=300)
    creator = PDFCreater.__new__(PDFCreater)
    creator.original_pdf_path = "synthetic.pdf"
    dual = creator.create_side_by_side_dual_pdf(original, translated, "unused.pdf", SimpleNamespace(dual_translate_first=first, input_file="synthetic.pdf"))
    path = tmp_path / "dual.pdf"
    dual.save(path)
    with pymupdf.open(path) as reopened:
        expected = 320 if first else 220
        assert sorted(round(link["from"].x0) for link in reopened[0].get_links()) == [20, 20, expected, expected]
    dual.close()
    original.close()
    translated.close()


@pytest.mark.parametrize("options", [{"rotation": 90}, {"crop": True}, {"height": 240}])
def test_uncertain_geometry_skips_links(tmp_path, caplog, options):
    original, translated = source(), source(**options)
    creator = PDFCreater.__new__(PDFCreater)
    creator.original_pdf_path = "synthetic.pdf"
    dual = creator.create_side_by_side_dual_pdf(original, translated, "unused.pdf", SimpleNamespace(dual_translate_first=False, input_file="synthetic.pdf"))
    assert translated[0].rotation == options.get("rotation", 0)
    assert creator.side_by_side_link_findings == [{"page": 1, "kind": "side_by_side_links_unmapped", "count": 4}]
    path = tmp_path / "dual.pdf"
    dual.save(path)
    with pymupdf.open(path) as reopened:
        assert not reopened[0].get_links()
    assert "links could not be preserved" in caplog.text
    dual.close()
    original.close()
    translated.close()


def test_chained_action_is_not_copied(tmp_path, caplog):
    original, translated = source(malicious=True), source()
    creator = PDFCreater.__new__(PDFCreater)
    creator.original_pdf_path = "synthetic.pdf"
    dual = creator.create_side_by_side_dual_pdf(original, translated, "unused.pdf", SimpleNamespace(dual_translate_first=False, input_file="synthetic.pdf"))
    path = tmp_path / "dual.pdf"
    dual.save(path)
    with pymupdf.open(path) as reopened:
        assert len(reopened[0].get_links()) == 3
    assert "links could not be preserved" in caplog.text
    dual.close()
    original.close()
    translated.close()


@pytest.mark.parametrize("side", ["original", "translated"])
@pytest.mark.parametrize("action", ["A/Next", "AA"])
def test_same_rect_unsafe_action_is_not_copied_or_attached_to_safe_link(tmp_path, side, action):
    original, translated = source(), source()
    document = original if side == "original" else translated
    page = document[0]
    links = page.get_links()
    document.xref_set_key(links[1]["xref"], "Rect", document.xref_get_key(links[0]["xref"], "Rect")[1])
    document.xref_set_key(links[1]["xref"], action, "<< /S /JavaScript /JS (malicious) >>")
    creator = PDFCreater.__new__(PDFCreater)
    creator.original_pdf_path = "synthetic.pdf"
    dual = creator.create_side_by_side_dual_pdf(original, translated, "unused.pdf", SimpleNamespace(dual_translate_first=False, input_file="synthetic.pdf"))
    assert creator.side_by_side_link_findings == [{"page": 1, "kind": "side_by_side_links_unmapped", "count": 1}]
    path = tmp_path / "dual.pdf"
    dual.save(path)
    with pymupdf.open(path) as reopened:
        links = reopened[0].get_links()
        assert len(links) == 3
        for link in links:
            xref = link["xref"]
            assert reopened.xref_get_key(xref, "A/S") == ("name", "/URI")
            assert reopened.xref_get_key(xref, "A/Next")[0] == "null"
            assert reopened.xref_get_key(xref, "AA")[0] == "null"
    dual.close()
    original.close()
    translated.close()


@pytest.mark.parametrize("failure", ["new_page", "links"])
def test_failure_restores_source_rotations_and_aborts(monkeypatch, failure):
    original, translated = source(rotation=90), source(rotation=270)
    creator = PDFCreater.__new__(PDFCreater)
    creator.original_pdf_path = "synthetic.pdf"
    if failure == "new_page":
        monkeypatch.setattr(pymupdf.Document, "new_page", lambda *_args, **_kwargs: (_ for _ in ()).throw(RuntimeError("page creation failed")))
    else:
        monkeypatch.setattr(pymupdf.Page, "get_links", lambda *_args, **_kwargs: (_ for _ in ()).throw(RuntimeError("link read failed")))
    with pytest.raises(RuntimeError, match="failed"):
        creator.create_side_by_side_dual_pdf(original, translated, "unused.pdf", SimpleNamespace(dual_translate_first=False, input_file="synthetic.pdf"))
    assert original[0].rotation == 90
    assert translated[0].rotation == 270
    original.close()
    translated.close()


@pytest.mark.parametrize("blank_side", ["original", "translated", "both"])
@pytest.mark.parametrize("with_link", [False, True])
def test_blank_pages_and_links_survive(tmp_path, blank_side, with_link):
    def blank():
        document = pymupdf.open()
        page = document.new_page(width=200, height=200)
        if with_link:
            page.insert_link({"kind": pymupdf.LINK_URI, "from": pymupdf.Rect(20, 40, 80, 50), "uri": "https://example.org/blank"})
        return document
    original = blank() if blank_side in {"original", "both"} else source()
    translated = blank() if blank_side in {"translated", "both"} else source()
    creator = PDFCreater.__new__(PDFCreater)
    creator.original_pdf_path = "synthetic.pdf"
    dual = creator.create_side_by_side_dual_pdf(original, translated, "unused.pdf", SimpleNamespace(dual_translate_first=False, input_file="synthetic.pdf"))
    path = tmp_path / "blank-dual.pdf"
    dual.save(path)
    with pymupdf.open(path) as reopened:
        links = reopened[0].get_links()
        expected = (1 if with_link else 0) * (2 if blank_side == "both" else 1) + (0 if blank_side == "both" else 2)
        assert len(links) == expected
        assert sum(link.get("uri") == "https://example.org/blank" for link in links) == (1 if with_link else 0) * (2 if blank_side == "both" else 1)
    dual.close()
    original.close()
    translated.close()


def test_actual_page_rendering_failure_is_not_suppressed(monkeypatch):
    original, translated = source(), source()
    creator = PDFCreater.__new__(PDFCreater)
    creator.original_pdf_path = "synthetic.pdf"
    monkeypatch.setattr(pymupdf.Page, "show_pdf_page", lambda *_args, **_kwargs: (_ for _ in ()).throw(RuntimeError("render failed")))
    with pytest.raises(RuntimeError, match="render failed"):
        creator.create_side_by_side_dual_pdf(original, translated, "unused.pdf", SimpleNamespace(dual_translate_first=False, input_file="synthetic.pdf"))
    original.close()
    translated.close()
