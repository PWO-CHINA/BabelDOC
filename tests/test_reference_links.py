import pymupdf
from babeldoc.format.pdf.high_level import fix_null_xref
from babeldoc.format.pdf.high_level import retain_safe_links


def sample_document():
    document = pymupdf.open()
    document.new_page()
    document.new_page()
    page = document[0]
    page.insert_text((40, 60), "10.1038/nmeth.4402")
    page.insert_link({"kind": pymupdf.LINK_URI, "from": pymupdf.Rect(40, 45, 180, 65), "uri": "https://doi.org/10.1038/nmeth.4402"})
    page.insert_link({"kind": pymupdf.LINK_GOTO, "from": pymupdf.Rect(40, 80, 180, 100), "page": 1, "to": pymupdf.Point(0, 0)})
    page.insert_link({"kind": pymupdf.LINK_URI, "from": pymupdf.Rect(40, 110, 180, 130), "uri": "javascript:alert(1)"})
    page.add_text_annot((40, 150), "not a link")
    content = document.tobytes()
    document.close()
    return pymupdf.open(stream=content, filetype="pdf")


def test_preparation_retains_safe_uri_and_internal_links():
    with sample_document() as document:
        fix_null_xref(document)
        with pymupdf.open(stream=document.tobytes(), filetype="pdf") as result:
            links = result[0].get_links()
            assert len(links) == 2
            assert links[0]["uri"] == "https://doi.org/10.1038/nmeth.4402"
            assert links[1]["page"] == 1
            assert links[0]["from"] == pymupdf.Rect(40, 45, 180, 65)


def test_preparation_removes_unsafe_actions_and_nonlink_annotations():
    with sample_document() as document:
        fix_null_xref(document)
        with pymupdf.open(stream=document.tobytes(), filetype="pdf") as result:
            assert not list(result[0].annots() or [])
            assert all(link.get("uri", "").startswith("https:") for link in result[0].get_links() if link["kind"] == pymupdf.LINK_URI)


def test_preparation_is_idempotent():
    with sample_document() as document:
        fix_null_xref(document)
        fix_null_xref(document)
        with pymupdf.open(stream=document.tobytes(), filetype="pdf") as result:
            assert len(result[0].get_links()) == 2


def named_document():
    document = pymupdf.open()
    document.new_page(width=300, height=400)
    document.new_page(width=300, height=400)
    for index in range(7):
        document[0].insert_link({"kind": pymupdf.LINK_GOTO, "from": pymupdf.Rect(10, 10 + index * 30, 100, 30 + index * 30), "page": 1, "to": pymupdf.Point(1, 2)})
    document = pymupdf.open(stream=document.tobytes(), filetype="pdf")
    page_xref = document[1].xref
    catalog = document.pdf_catalog()
    document.xref_set_key(catalog, "Names", f"<</Dests <</Names [(ok) [{page_xref} 0 R /XYZ 50 300 0] (duplicate) [{page_xref} 0 R /XYZ 50 300 0] (duplicate) [{page_xref} 0 R /XYZ 60 300 0] (outside) [{page_xref} 0 R /XYZ 9999 300 0]]>>>>")
    links = document[0].get_links()
    actions = [
        "<</S/GoTo/D(ok)>>",
        "<</S/GoTo/D(duplicate)>>",
        "<</S/GoTo/D(missing)>>",
        "<</S/GoTo/D(outside)>>",
        "<</S/GoToR/F(secret.pdf)/D(ok)>>",
        "<</S/JavaScript/JS(app.alert\\(1\\))>>",
        "<</S/GoTo/D(ok)/Next <</S/JavaScript/JS(app.alert\\(1\\))>>>>",
    ]
    for link, action in zip(links, actions, strict=True):
        document.xref_set_key(link["xref"], "A", action)
    return pymupdf.open(stream=document.tobytes(), filetype="pdf")


def test_named_destinations_are_resolved_only_when_unique_and_safe(caplog):
    with named_document() as document:
        retain_safe_links(document)
        with pymupdf.open(stream=document.tobytes(), filetype="pdf") as result:
            links = result[0].get_links()
            assert len(links) == 1
            assert links[0]["kind"] == pymupdf.LINK_GOTO
            assert links[0]["page"] == 1
            assert links[0]["to"] == pymupdf.Point(50, 100)
            assert links[0]["from"] == pymupdf.Rect(10, 10, 100, 30)
        assert "Unresolved or ambiguous internal named destination" in caplog.text


def test_fith_destination_requires_visible_target_coordinate():
    with named_document() as document:
        target = document[1].xref
        document.xref_set_key(document.pdf_catalog(), "Names", f"<</Dests <</Names [(ok) [{target} 0 R /FitH 300]]>>>>")
        retain_safe_links(document)
        with pymupdf.open(stream=document.tobytes(), filetype="pdf") as result:
            links = result[0].get_links()
            assert len(links) == 1
            assert links[0]["to"] == pymupdf.Point(0, 100)
    with named_document() as document:
        target = document[1].xref
        document.xref_set_key(document.pdf_catalog(), "Names", f"<</Dests <</Names [(ok) [{target} 0 R /FitH 500]]>>>>")
        retain_safe_links(document)
        with pymupdf.open(stream=document.tobytes(), filetype="pdf") as result:
            assert not result[0].get_links()
