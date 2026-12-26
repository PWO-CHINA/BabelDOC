import hashlib
import json
from types import SimpleNamespace

import pymupdf
from babeldoc.reference_review import register
from babeldoc.reference_review import write_review


def test_manually_registered_cross_page_fragments_are_bound_to_output(tmp_path):
    """Exercise reporting separately; records are not produced from a shared IR."""
    fragments = [
        "3. Reed, C. A title that continues",
        "across pages. Journal 3, 50-60 (2022).",
    ]
    output = tmp_path / "synthetic.pdf"
    with pymupdf.open() as document:
        for fragment in fragments:
            page = document.new_page(width=500, height=200)
            page.insert_text((30, 70), fragment)
        document.save(output)

    config = SimpleNamespace()
    for page_index, fragment in enumerate(fragments):
        register(config, {
            "page": page_index,
            "id": f"fragment-{page_index}",
            "source": fragment,
            "box": [20, 110, 480, 150],
        })

    report = write_review(output, config, None, [])
    persisted = json.loads(output.with_suffix(".pdf.reference-review.json").read_text(encoding="utf-8"))
    assert persisted == report
    assert report["output_sha256"] == hashlib.sha256(output.read_bytes()).hexdigest()
    assert report["status"] == "requires_human_review"
    assert [(row["source"], row["output_page"], row["status"]) for row in report["references"]] == [
        (fragments[0], 1, "unverified_title_boundary"),
        (fragments[1], 2, "unverified_title_boundary"),
    ]
