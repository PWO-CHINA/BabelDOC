import pymupdf

from babeldoc.format.pdf.high_level import fix_null_xref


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
