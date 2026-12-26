from __future__ import annotations

import hashlib
import json
import logging
import math
import os
import re
import tempfile
from dataclasses import dataclass
from pathlib import Path
from urllib.parse import unquote
from urllib.parse import urlsplit

import pymupdf

DOI = re.compile(r"10\.\d{4,9}/[^\s]+", re.IGNORECASE)
logger = logging.getLogger(__name__)
MAX_REVIEW_BYTES = 8 * 1024 * 1024


@dataclass(frozen=True)
class ReviewBinding:
    pdf_sha256: str
    review_sha256: str
    review_identity: tuple[int, ...]


def _identity(stat):
    identity = (stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime_ns)
    return identity if os.name == "nt" else (*identity, stat.st_ctime_ns)


def _read_review(path):
    if path.is_symlink():
        raise ValueError("Reference report must not be a symbolic link")
    with path.open("rb") as stream:
        identity = _identity(os.fstat(stream.fileno()))
        content = stream.read(MAX_REVIEW_BYTES + 1)
        if (len(content) > MAX_REVIEW_BYTES or _identity(os.fstat(stream.fileno())) != identity
                or path.is_symlink() or _identity(path.stat()) != identity):
            raise ValueError("Reference report changed or exceeds the size limit")
    return content, identity


def _pdf_digest(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        identity = _identity(os.fstat(stream.fileno()))
        while chunk := stream.read(1024 * 1024):
            digest.update(chunk)
        if _identity(os.fstat(stream.fileno())) != identity or _identity(path.stat()) != identity:
            raise ValueError("Output PDF changed while being read")
    return digest.hexdigest(), identity


def _decode_review(content):
    report = json.loads(content)
    if (not isinstance(report, dict) or type(report.get("schema_version")) is not int
            or report["schema_version"] != 1 or report.get("status") != "requires_human_review"
            or report.get("semantic_accuracy_verified") is not False
            or report.get("dual_layout", "mono") not in {"mono", "alternating", "side_by_side"}):
        raise ValueError("Invalid reference report")
    rows, findings = report.get("references"), report.get("link_findings")
    if (not isinstance(rows, list) or type(report.get("reference_count")) is not int
            or report["reference_count"] != len(rows) or not isinstance(findings, list)
            or any(not isinstance(item, dict) or not isinstance(item.get("kind"), str) for item in findings)):
        raise ValueError("Invalid reference report contents")
    for row in rows:
        if (not isinstance(row, dict) or type(row.get("output_page")) is not int or row["output_page"] < 1
                or not isinstance(row.get("source"), str) or not isinstance(row.get("box"), list)
                or len(row["box"]) != 4
                or any(type(value) not in (int, float) or not math.isfinite(value) for value in row["box"])
                or (row.get("title") and any(not isinstance(row.get(key), str) for key in ("prefix", "title", "suffix")))):
            raise ValueError("Invalid reference report row")
    return report


def _publish_review(path, report):
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=path.parent,
                                         prefix=path.name + ".", suffix=".writing", delete=False) as stream:
            temporary = Path(stream.name)
            json.dump(report, stream, ensure_ascii=False, indent=2)
        os.link(temporary, path)
    finally:
        if temporary is not None:
            try:
                temporary.unlink(missing_ok=True)
            except OSError:
                logger.warning("Could not remove temporary reference report %s", temporary)


def register(config, record):
    if not hasattr(config, "reference_review_records"):
        config.reference_review_records = {}
    if (type(record.get("page")) is not int or record["page"] < 0
            or not isinstance(record.get("id"), str) or not record["id"]):
        raise ValueError("Invalid reference record identity")
    key = (record["page"], record["id"])
    existing = config.reference_review_records.get(key)
    if existing is not None:
        original = {name: value for name, value in existing.items() if name not in {"candidate", "status"}}
        if original != record:
            raise ValueError("Conflicting reference records have the same identity")
        return
    config.reference_review_records[key] = record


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
    if text.find(identifier.lower(), start + 1) >= 0:
        return []
    selected = characters[start:start + len(identifier)]
    if not selected:
        return []
    if max(character["bbox"][1] for character in selected) >= min(character["bbox"][3] for character in selected):
        return []
    bounds = pymupdf.Rect(selected[0]["bbox"])
    for character in selected[1:]:
        bounds |= pymupdf.Rect(character["bbox"])
    return [bounds]


def realign_links(document, records, selected_pages=None):
    findings = []
    by_page = {}
    for record in records:
        by_page.setdefault(record["page"], []).append(record)
    for output_page_number, page in enumerate(document):
        source_page_number = selected_pages[output_page_number] if selected_pages is not None else output_page_number
        entries = by_page.get(source_page_number, [])
        links = page.get_links()
        if entries and not links:
            findings.append({"page": output_page_number + 1, "kind": "no_links"})
        updated_links = {}
        for link in links:
            uri = link.get("uri", "")
            parsed = urlsplit(uri)
            if parsed.hostname not in {"doi.org", "dx.doi.org"}:
                continue
            identifier = unquote(parsed.path.lstrip("/"))
            matches = [record for record in entries if identifier and identifier.casefold() in compact(record["source"]).casefold()]
            if len(matches) != 1:
                findings.append({"page": output_page_number + 1, "kind": "unmapped_doi_link"})
                continue
            record = matches[0]
            if link.get("from") is None:
                findings.append({"page": output_page_number + 1, "kind": "unmapped_doi_link", "reference_id": record["id"]})
                continue
            area = reference_box(page, record)
            hits = anchor_rectangles(page, identifier, area)
            if len(hits) != 1:
                findings.append({"page": output_page_number + 1, "kind": "unmapped_doi_link", "reference_id": record["id"]})
                continue
            updated = dict(link)
            updated["from"] = hits[0]
            updated_links[link["xref"]] = updated
        for link in links:
            uri = link.get("uri", "")
            if urlsplit(uri).hostname not in {"www.ncbi.nlm.nih.gov", "pubmed.ncbi.nlm.nih.gov"}:
                continue
            if link.get("from") is None:
                findings.append({"page": output_page_number + 1, "kind": "unmapped_medline_link"})
                continue
            center = (link["from"].tl + link["from"].br) / 2
            candidates = [(record, reference_box(page, record)) for record in entries
                          if (reference_box(page, record) + (-2, -2, 2, 2)).contains(center)]
            if len(candidates) != 1:
                findings.append({"page": output_page_number + 1, "kind": "unmapped_medline_link"})
                continue
            record, area = candidates[0]
            label = record["source"].strip()
            label = label if label in {"Medline", "PubMed"} else "Medline"
            hits = page.search_for(label, clip=area + (-1, -1, 1, 1))
            if len(hits) != 1:
                findings.append({"page": output_page_number + 1, "kind": "unmapped_medline_link", "reference_id": record["id"]})
                continue
            updated = dict(link)
            updated["from"] = hits[0]
            updated_links[link["xref"]] = updated
        for link in updated_links.values():
            if link.get("from") is not None:
                page.update_link(link)
        if updated_links:
            findings.append({"page": output_page_number + 1, "kind": "unverified_link_underline_appearance"})
    return findings


def write_review(path, config, selected_pages, link_findings):
    path = Path(path)
    output_sha256, output_identity = _pdf_digest(path)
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
            if not 0 <= output_page < len(document):
                row["metadata_status"] = "unverifiable_page_mapping"
                row["status"] = row.get("status", "unverified_title_boundary" if not record.get("title") else "no_verified_response")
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
    if _pdf_digest(path) != (output_sha256, output_identity):
        raise ValueError("Output PDF changed during reference review")
    report = {
        "schema_version": 1,
        "output_sha256": output_sha256,
        "reference_count": len(rows),
        "status": "requires_human_review",
        "semantic_accuracy_verified": False,
        "finding_page_space": "output",
        "link_findings": [*link_findings, {"kind": "unverified_reference_coverage"}],
        "references": rows,
    }
    review_path = path.with_suffix(path.suffix + ".reference-review.json")
    _publish_review(review_path, report)
    return report


def write_dual_review(path, config, selected_pages, link_findings, mode, first):
    if mode not in {"alternating", "side_by_side"}:
        raise ValueError("unsupported dual PDF layout")
    path = Path(path)
    output_sha256, output_identity = _pdf_digest(path)
    records = list(getattr(config, "reference_review_records", {}).values())
    rows = []
    with pymupdf.open(path) as document:
        page_count = len(document)
        for record in records:
            source_page = record["page"]
            if selected_pages is not None:
                if source_page not in selected_pages:
                    continue
                source_page = selected_pages.index(source_page)
            output_page = source_page * 2 + (0 if first else 1) if mode == "alternating" else source_page
            row = dict(record)
            row["output_page"] = output_page + 1
            row["status"] = row.get("status", "unverified_title_boundary" if not record.get("title") else "no_verified_response")
            row["metadata_status"] = "unverifiable_page_mapping"
            if mode == "alternating" and 0 <= output_page < len(document):
                text = document[output_page].get_textbox(reference_box(document[output_page], record) + (-1, -1, 1, 1))
                protected = [record.get("prefix", ""), record.get("suffix", "")] if record.get("title") else [record["source"]]
                row["metadata_status"] = "text_present" if all(compact(value) in compact(text) for value in protected) else "requires_review"
            rows.append(row)
    if _pdf_digest(path) != (output_sha256, output_identity):
        raise ValueError("Output PDF changed during reference review")
    findings = []
    for finding in link_findings:
        mapped = dict(finding)
        if "page" in mapped:
            page = mapped["page"]
            if type(page) is int and page >= 1:
                output_page = (page - 1) * 2 + (1 if first else 2) if mode == "alternating" else page
                if output_page <= page_count:
                    mapped["page"] = output_page
                else:
                    mapped.pop("page")
                    mapped["page_mapping"] = "unverifiable"
            else:
                mapped.pop("page")
                mapped["page_mapping"] = "unverifiable"
        findings.append(mapped)
    if rows:
        findings.append({"kind": "unverified_dual_link_mapping"})
    findings.append({"kind": "unverified_reference_coverage"})
    report = {
        "schema_version": 1,
        "output_sha256": output_sha256,
        "reference_count": len(rows),
        "status": "requires_human_review",
        "semantic_accuracy_verified": False,
        "finding_page_space": "output",
        "dual_layout": mode,
        "link_findings": findings,
        "references": rows,
    }
    review_path = path.with_suffix(path.suffix + ".reference-review.json")
    _publish_review(review_path, report)
    return report


def finalize_review(path, binding):
    path = Path(path)
    review_path = path.with_suffix(path.suffix + ".reference-review.json")
    content, review_identity = _read_review(review_path)
    if (not isinstance(binding, ReviewBinding) or review_identity != binding.review_identity
            or hashlib.sha256(content).hexdigest() != binding.review_sha256):
        raise ValueError("Reference report changed after capture")
    report = _decode_review(content)
    if report.get("output_sha256") != binding.pdf_sha256:
        raise ValueError("Reference report does not match the pre-finalization PDF")
    pdf_digest, pdf_identity = _pdf_digest(path)
    with pymupdf.open(path) as document:
        for row in report["references"]:
            if report.get("dual_layout") == "side_by_side":
                row["metadata_status"] = "unverifiable_page_mapping"
                continue
            output_page = row["output_page"] - 1
            if not 0 <= output_page < len(document):
                row["metadata_status"] = "unverifiable_page_mapping"
                continue
            page = document[output_page]
            text = page.get_textbox(reference_box(page, row) + (-1, -1, 1, 1))
            protected = [row.get("prefix", ""), row.get("suffix", "")] if row.get("title") else [row["source"]]
            row["metadata_status"] = "text_present" if all(compact(value) in compact(text) for value in protected) else "requires_review"
    if _pdf_digest(path) != (pdf_digest, pdf_identity):
        raise ValueError("Output PDF changed during reference finalization")
    if pdf_digest != binding.pdf_sha256:
        report["link_findings"].append({"kind": "unverified_pdf_postprocessing_provenance"})
    report["output_sha256"] = pdf_digest
    temporary = None
    try:
        with tempfile.NamedTemporaryFile(mode="w", encoding="utf-8", dir=review_path.parent,
                                         prefix=review_path.name + ".", suffix=".finalizing", delete=False) as stream:
            temporary = Path(stream.name)
            json.dump(report, stream, ensure_ascii=False, indent=2)
        current_content, current_identity = _read_review(review_path)
        if (current_identity != review_identity or hashlib.sha256(current_content).hexdigest() != binding.review_sha256
                or _pdf_digest(path) != (pdf_digest, pdf_identity)):
            raise ValueError("Reference report or output PDF changed during finalization")
        temporary.replace(review_path)
    finally:
        if temporary is not None and temporary.exists():
            temporary.unlink()


def merge_reference_reviews(output_path, pdf_paths):
    output_path = Path(output_path)
    paths = [Path(path) for path in pdf_paths]
    if not paths or len({path.resolve() for path in paths}) != len(paths) or any(path.resolve() == output_path.resolve() for path in paths):
        raise ValueError("invalid merge inputs")
    rows, findings, offset, layout, alternating_parity = [], [], 0, None, None
    for part_index, path in enumerate(paths, 1):
        review_path = path.with_suffix(path.suffix + ".reference-review.json")
        content, review_identity = _read_review(review_path)
        report = _decode_review(content)
        pdf_digest, pdf_identity = _pdf_digest(path)
        part_layout = report.get("dual_layout", "mono")
        references, part_findings = report.get("references"), report.get("link_findings")
        if (part_layout not in ("mono", "alternating", "side_by_side") or (layout is not None and layout != part_layout)
                or type(report.get("schema_version")) is not int or report["schema_version"] != 1
                or report.get("status") != "requires_human_review" or report.get("semantic_accuracy_verified") is not False
                or (part_layout == "alternating" and report.get("finding_page_space") != "output")
                or not isinstance(references, list) or not isinstance(part_findings, list)
                or type(report.get("reference_count")) is not int or report["reference_count"] != len(references)
                or report.get("output_sha256") != pdf_digest):
            raise ValueError("invalid or stale review")
        layout = part_layout
        with pymupdf.open(path) as document:
            page_count = len(document)
        if not page_count or (layout == "alternating" and page_count % 2):
            raise ValueError("invalid part page count")
        mapping = {}
        for row in references:
            if (not isinstance(row, dict) or type(row.get("page")) is not int or row["page"] < 0
                    or type(row.get("output_page")) is not int or not 1 <= row["output_page"] <= page_count
                    or not isinstance(row.get("id"), str) or not row["id"] or not isinstance(row.get("source"), str)
                    or not isinstance(row.get("box"), list) or len(row["box"]) != 4
                    or any(type(value) not in (int, float) for value in row["box"])
                    or not isinstance(row.get("metadata_status"), str) or not isinstance(row.get("status"), str)):
                raise ValueError("invalid reference mapping")
            logical_page = (row["output_page"] - 1) // 2 if layout == "alternating" else row["output_page"] - 1
            if row["page"] in mapping and mapping[row["page"]] != logical_page:
                raise ValueError("ambiguous reference mapping")
            mapping[row["page"]] = logical_page
            rows.append({**row, "output_page": row["output_page"] + offset, "part_index": part_index})
        if len(set(mapping.values())) != len(mapping) or any(mapping[left] >= mapping[right] for left, right in zip(sorted(mapping), sorted(mapping)[1:], strict=False)):
            raise ValueError("ambiguous reference page order")
        if layout == "alternating" and len({row["output_page"] % 2 for row in references}) > 1:
            raise ValueError("ambiguous alternating layout")
        if layout == "alternating" and references:
            parity = references[0]["output_page"] % 2
            if alternating_parity is not None and parity != alternating_parity:
                raise ValueError("inconsistent alternating order")
            alternating_parity = parity
        for finding in part_findings:
            if not isinstance(finding, dict):
                raise ValueError("invalid finding")
            merged_finding = dict(finding)
            if "page" in finding:
                page = finding["page"]
                if type(page) is not int or not 1 <= page <= page_count:
                    raise ValueError("invalid finding page")
                merged_finding["page"] += offset
            merged_finding["part_index"] = part_index
            findings.append(merged_finding)
        if (_pdf_digest(path) != (pdf_digest, pdf_identity) or review_path.is_symlink()
                or _identity(review_path.stat()) != review_identity):
            raise ValueError("part PDF or reference report changed during merge")
        offset += page_count
    output_sha256, output_identity = _pdf_digest(output_path)
    with pymupdf.open(output_path) as document:
        if len(document) != offset:
            raise ValueError("merged page count mismatch")
    if _pdf_digest(output_path) != (output_sha256, output_identity):
        raise ValueError("merged output changed during reference review")
    findings.append({"kind": "unverified_part_page_selection_and_merge_content"})
    if layout == "alternating":
        findings.append({"kind": "unverified_alternating_order_and_link_page_mapping"})
    merged = {"schema_version": 1, "output_sha256": output_sha256,
              "reference_count": len(rows), "status": "requires_human_review", "semantic_accuracy_verified": False,
              "finding_page_space": "output", "link_findings": findings, "references": rows}
    if layout != "mono":
        merged["dual_layout"] = layout
    _publish_review(output_path.with_suffix(output_path.suffix + ".reference-review.json"), merged)
    return merged


def capture_review_hashes(result):
    paths = {
        getattr(result, name, None)
        for name in ("mono_pdf_path", "dual_pdf_path", "no_watermark_mono_pdf_path", "no_watermark_dual_pdf_path")
    }
    hashes = {}
    for value in paths:
        if not value:
            continue
        path = Path(value)
        review_path = path.with_suffix(path.suffix + ".reference-review.json")
        if not review_path.exists() and not review_path.is_symlink():
            continue
        try:
            content, identity = _read_review(review_path)
            report = _decode_review(content)
            digest, _ = _pdf_digest(path)
            if (report.get("output_sha256") != digest or review_path.is_symlink()
                    or _identity(review_path.stat()) != identity):
                raise ValueError("Reference report does not match the generated PDF")
            hashes[path] = ReviewBinding(digest, hashlib.sha256(content).hexdigest(), identity)
        except Exception:
            logger.warning("Reference report could not be captured for an output; its status is unknown")
    return hashes


def finalize_reviews(result, expected_hashes):
    paths = {
        getattr(result, name, None)
        for name in ("mono_pdf_path", "dual_pdf_path", "no_watermark_mono_pdf_path", "no_watermark_dual_pdf_path")
    }
    for path in paths:
        if path:
            expected = expected_hashes.get(Path(path))
            if expected is not None:
                try:
                    finalize_review(path, expected)
                except Exception:
                    logger.warning("Reference report could not be finalized for an output; its status is unknown")
