import hashlib
import json
from types import SimpleNamespace

import pymupdf
import pytest
from babeldoc.reference_review import merge_reference_reviews
from babeldoc.reference_review import write_dual_review
from babeldoc.reference_review import write_review


def pdf(path, count):
    document = pymupdf.open()
    for _ in range(count):
        document.new_page()
    document.save(path)
    document.close()


def sidecar(path):
    return path.with_suffix(".pdf.reference-review.json")


def config():
    row = {"page": 3, "id": "synthetic", "box": [0, 0, 10, 10], "source": "synthetic", "title": ""}
    return SimpleNamespace(reference_review_records={(3, "synthetic"): row})


@pytest.mark.parametrize("layout,part_pages,expected", [("mono", 2, [2, 4]), ("side_by_side", 2, [2, 4]), ("alternating", 4, [4, 8])])
def test_merge_selected_pages(tmp_path, layout, part_pages, expected):
    parts = [tmp_path / "one.pdf", tmp_path / "two.pdf"]
    output = tmp_path / "merged.pdf"
    for part in parts:
        pdf(part, part_pages)
        if layout == "mono":
            write_review(part, config(), [1, 3], [{"page": 2, "kind": "test"}])
        else:
            write_dual_review(part, config(), [1, 3], [{"page": 2, "kind": "test"}], layout, False)
    pdf(output, part_pages * 2)
    report = merge_reference_reviews(output, parts)
    assert [row["output_page"] for row in report["references"]] == expected
    assert report["finding_page_space"] == "output"
    assert [item["page"] for item in report["link_findings"] if item["kind"] == "test"] == expected
    assert report["output_sha256"] == hashlib.sha256(output.read_bytes()).hexdigest()
    assert report["semantic_accuracy_verified"] is False
    assert any(item["kind"] == "unverified_part_page_selection_and_merge_content" for item in report["link_findings"])
    with pytest.raises(FileExistsError):
        merge_reference_reviews(output, parts)


@pytest.mark.parametrize("failure", ["missing", "hash", "schema", "page", "layout"])
def test_invalid_part_refused(tmp_path, failure):
    part, output = tmp_path / "part.pdf", tmp_path / "out.pdf"
    pdf(part, 2)
    pdf(output, 2)
    write_review(part, config(), [1, 3], [])
    data = json.loads(sidecar(part).read_text(encoding="utf-8"))
    if failure == "missing":
        sidecar(part).unlink()
    else:
        if failure == "hash":
            data["output_sha256"] = "0" * 64
        elif failure == "schema":
            data["schema_version"] = 2
        elif failure == "page":
            data["references"][0]["output_page"] = 3
        else:
            data["dual_layout"] = "unknown"
        sidecar(part).write_text(json.dumps(data), encoding="utf-8")
    with pytest.raises((ValueError, FileNotFoundError)):
        merge_reference_reviews(output, [part])
    assert not sidecar(output).exists()


def test_legacy_alternating_findings_without_page_space_are_rejected(tmp_path):
    part, output = tmp_path / "part.pdf", tmp_path / "out.pdf"
    pdf(part, 4)
    pdf(output, 4)
    write_dual_review(part, config(), [1, 3], [{"page": 2, "kind": "test"}], "alternating", False)
    data = json.loads(sidecar(part).read_text(encoding="utf-8"))
    del data["finding_page_space"]
    sidecar(part).write_text(json.dumps(data), encoding="utf-8")
    with pytest.raises(ValueError, match="invalid or stale"):
        merge_reference_reviews(output, [part])
    assert not sidecar(output).exists()
