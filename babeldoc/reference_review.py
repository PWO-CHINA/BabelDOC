from __future__ import annotations

import hashlib
import json
import re
from pathlib import Path
from urllib.parse import unquote, urlsplit

import pymupdf


DOI = re.compile(r"10\.\d{4,9}/[^\s]+", re.IGNORECASE)


def register(config, record):
    if not hasattr(config, "reference_review_records"):
        config.reference_review_records = {}
    key = (record["page"], record["id"])
    config.reference_review_records.setdefault(key, record)


def record_result(config, page, identifier, candidate, accepted):
    record = getattr(config, "reference_review_records", {}).get((page, identifier))
    if record is not None:
        record["candidate"] = candidate
        record["status"] = "candidate_requires_review" if accepted and candidate.strip() != record.get("title", "").strip() else "original_retained"


def compact(text):
    return "".join(text.split())


def reference_box(page, record):
    left, bottom, right, top = record["box"]
    return pymupdf.Rect(left, page.rect.height - top, right, page.rect.height - bottom)


def anchor_rectangles(page, identifier, area):
    hits = page.search_for(identifier, clip=area + (-1, -1, 1, 1))
    if hits:
        return hits
    characters = []
    for block in page.get_text("rawdict", clip=area + (-1, -1, 1, 1))["blocks"]:
        for line in block.get("lines", []):
            for span in line["spans"]:
                for character in span["chars"]:
                    if not character["c"].isspace():
                        characters.append(character)
    text = "".join(character["c"] for character in characters).lower()
    start = text.find(identifier.lower())
    if start < 0:
        return []
    selected = characters[start:start + len(identifier)]
    if not selected:
        return []
    bounds = pymupdf.Rect(selected[0]["bbox"])
    for character in selected[1:]:
        bounds |= pymupdf.Rect(character["bbox"])
    return [bounds]


def remove_stale_link_underlines(page, entries, links):
    reference_links = [link for link in links
                       if any((reference_box(page, record) + (-2, -2, 2, 2)).contains((link["from"].tl + link["from"].br) / 2)
                              for record in entries)]
    rectangles = []
    for drawing in page.get_drawings():
        bounds = drawing["rect"]
        if (drawing.get("fill") == (0.0, 0.0, 1.0)
                and 0 < bounds.height <= 0.3
                and bounds.width > 2
                and len(drawing["items"]) == 1
                and drawing["items"][0][0] == "re"
                and any(link["from"].contains(bounds) for link in reference_links)):
            rectangles.append(bounds)
    if not rectangles:
        return False
    for bounds in rectangles:
        page.add_redact_annot(bounds + (-0.01, -0.01, 0.01, 0.01), fill=False, cross_out=False)
    page.apply_redactions(images=pymupdf.PDF_REDACT_IMAGE_NONE,
                          graphics=pymupdf.PDF_REDACT_LINE_ART_REMOVE_IF_COVERED,
                          text=pymupdf.PDF_REDACT_TEXT_NONE)
    return True


def realign_links(document, records, selected_pages=None):
    findings = []
    by_page = {}
    for record in records:
        by_page.setdefault(record["page"], []).append(record)
    for output_page_number, page in enumerate(document):
        source_page_number = selected_pages[output_page_number] if selected_pages is not None else output_page_number
        entries = by_page.get(source_page_number, [])
        links = page.get_links()
        removed_underlines = remove_stale_link_underlines(page, entries, links)
        updated_links = {link["xref"]: dict(link) for link in links}
        for link in links:
            uri = link.get("uri", "")
            parsed = urlsplit(uri)
            if parsed.hostname not in {"doi.org", "dx.doi.org"}:
                continue
            identifier = unquote(parsed.path.lstrip("/"))
            matches = [record for record in entries if identifier.casefold() in compact(record["source"]).casefold()]
            if len(matches) != 1:
                continue
            record = matches[0]
            area = reference_box(page, record)
            hits = anchor_rectangles(page, identifier, area)
            if not hits:
                findings.append({"page": output_page_number + 1, "kind": "unmapped_doi_link", "reference_id": record["id"]})
                continue
            updated = dict(link)
            updated["from"] = hits[0]
            for hit in hits[1:]:
                updated["from"] |= hit
            updated_links[link["xref"]] = updated
        for link in links:
            uri = link.get("uri", "")
            if urlsplit(uri).hostname not in {"www.ncbi.nlm.nih.gov", "pubmed.ncbi.nlm.nih.gov"}:
                continue
            center = (link["from"].tl + link["from"].br) / 2
            candidates = [(record, reference_box(page, record)) for record in entries
                          if (reference_box(page, record) + (-2, -2, 2, 2)).contains(center)]
            if len(candidates) != 1:
                findings.append({"page": output_page_number + 1, "kind": "unmapped_medline_link"})
                continue
            record, area = candidates[0]
            hits = page.search_for("Medline", clip=area + (-1, -1, 1, 1))
            if len(hits) != 1:
                findings.append({"page": output_page_number + 1, "kind": "unmapped_medline_link", "reference_id": record["id"]})
                continue
            updated = dict(link)
            updated["from"] = hits[0]
            updated_links[link["xref"]] = updated
        if removed_underlines:
            document.xref_set_key(page.xref, "Annots", "null")
            for link in updated_links.values():
                page.insert_link({key: value for key, value in link.items() if key not in {"xref", "id"}})
        else:
            for link in updated_links.values():
                page.update_link(link)
    return findings


def write_review(path, config, selected_pages, link_findings):
    path = Path(path)
    records = list(getattr(config, "reference_review_records", {}).values())
    rows = []
    with pymupdf.open(path) as document:
        for record in records:
            source_page = record["page"]
            if selected_pages is not None:
                if source_page not in selected_pages:
                    continue
                output_page = selected_pages.index(source_page)
            else:
                output_page = source_page
            row = dict(record)
            row["output_page"] = output_page + 1
            if output_page >= len(document):
                row["metadata_status"] = "unverifiable_page_mapping"
                rows.append(row)
                continue
            page = document[output_page]
            text = page.get_textbox(reference_box(page, record) + (-1, -1, 1, 1))
            protected = [record.get("prefix", ""), record.get("suffix", "")]
            if not record.get("title"):
                protected = [record["source"]]
            row["metadata_status"] = "text_present" if all(compact(value) in compact(text) for value in protected) else "requires_review"
            row["status"] = row.get("status", "unverified_title_boundary" if not record.get("title") else "no_verified_response")
            rows.append(row)
    report = {
        "schema_version": 1,
        "output_sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
        "reference_count": len(rows),
        "status": "requires_human_review",
        "semantic_accuracy_verified": False,
        "link_findings": link_findings,
        "references": rows,
    }
    review_path = path.with_suffix(path.suffix + ".reference-review.json")
    with review_path.open("x", encoding="utf-8") as stream:
        json.dump(report, stream, ensure_ascii=False, indent=2)
    return report


def finalize_review(path):
    path = Path(path)
    review_path = path.with_suffix(path.suffix + ".reference-review.json")
    if not review_path.is_file():
        return
    report = json.loads(review_path.read_text(encoding="utf-8"))
    with pymupdf.open(path) as document:
        for row in report["references"]:
            output_page = row["output_page"] - 1
            if not 0 <= output_page < len(document):
                row["metadata_status"] = "unverifiable_page_mapping"
                continue
            page = document[output_page]
            text = page.get_textbox(reference_box(page, row) + (-1, -1, 1, 1))
            protected = [row.get("prefix", ""), row.get("suffix", "")] if row.get("title") else [row["source"]]
            row["metadata_status"] = "text_present" if all(compact(value) in compact(text) for value in protected) else "requires_review"
    report["output_sha256"] = hashlib.sha256(path.read_bytes()).hexdigest()
    temporary = review_path.with_suffix(review_path.suffix + ".finalizing")
    with temporary.open("x", encoding="utf-8") as stream:
        json.dump(report, stream, ensure_ascii=False, indent=2)
    temporary.replace(review_path)


def finalize_reviews(result):
    paths = {
        getattr(result, name, None)
        for name in ("mono_pdf_path", "dual_pdf_path", "no_watermark_mono_pdf_path", "no_watermark_dual_pdf_path")
    }
    for path in paths:
        if path:
            finalize_review(path)
