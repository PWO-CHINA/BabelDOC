"""Thin, sequential file service for the Rust writer stages.

The document objects persist between calls. Branches and retry belong to Rust;
PDF operations retain the existing writer's subprocess and fallback behavior.
"""

import asyncio
import concurrent.futures
import logging
import os
import tempfile
from pathlib import Path
from types import SimpleNamespace

import pymupdf

from babeldoc.format.pdf.document_il.backend.pdf_creater import PDFCreater

logger = logging.getLogger(__name__)


class WriterFileService:
    cleanup_methods = frozenset({"close"})

    def __init__(self, config, mediabox_data, original_path):
        self.config = config
        self.mediabox_data = mediabox_data
        self.creator = PDFCreater.__new__(PDFCreater)
        self.creator.original_pdf_path = original_path
        self.creator.translation_config = config
        self.documents = []
        self.translated = self.original = self.dual = None
        self.glossary_path = None
        self.reference_selected_pages = None
        self.reference_link_findings = []
        self.dual_review_mode = None
        self.dual_review_first = None
        self.dual_link_findings = []

    def _own(self, pdf):
        self.documents.append(pdf)
        return pdf

    def open_translated(self, path):
        self.translated = self._own(pymupdf.open(path))

    def open_translated_bytes(self, data):
        self.translated = self._own(pymupdf.open(stream=data, filetype="pdf"))

    def open_original(self, path):
        self.original = self._own(pymupdf.open(path))

    def open_original_bytes(self, data):
        self.original = self._own(pymupdf.open(stream=data, filetype="pdf"))

    def subset_mono(self):
        self.translated = self._own(
            self.creator.subset_fonts_in_subprocess(
                self.translated, self.config, tag="mono"
            )
        )

    def subset_debug(self):
        self.original = self._own(
            self.creator.subset_fonts_in_subprocess(
                self.original, self.config, tag="debug"
            )
        )

    def restore_media_box(self):
        if self.mediabox_data:
            for xref, page_box_data in self.mediabox_data.items():
                for name, box in page_box_data.items():
                    self.translated.xref_set_key(xref, name, box)
        records = list(getattr(self.config, "reference_review_records", {}).values())
        if not records:
            self.reference_link_findings = []
            return
        from babeldoc.reference_review import realign_links

        try:
            self.reference_link_findings = realign_links(self.translated, records)
        except (asyncio.CancelledError, concurrent.futures.CancelledError):
            raise
        except Exception:
            logger.exception(
                "reference link realignment failed; link changes may be incomplete"
            )
            self.reference_link_findings = [{"kind": "link_realign_failed"}]

    def keep_translated(self, pages):
        self.reference_selected_pages = sorted(pages)
        selected = {source_page + 1: index + 1 for index, source_page in enumerate(self.reference_selected_pages)}
        self.reference_link_findings = [
            {**finding, "page": selected[finding["page"]]} if "page" in finding else finding
            for finding in self.reference_link_findings
            if "page" not in finding or finding["page"] in selected
        ]
        self.translated.delete_pages(
            list(set(range(len(self.translated))) - set(pages))
        )

    def keep_original(self, pages):
        self.original.delete_pages(list(set(range(len(self.original))) - set(pages)))

    def save_decompressed_mono(self, path):
        self.translated.save(path, expand=True, pretty=True)

    def save_decompressed_dual(self, path):
        self.dual.save(path, expand=True, pretty=True)

    def _save(self, pdf, path, garbage, clean, tag):
        output = Path(path)
        temporary_dir = None
        temporary = None
        try:
            temporary_dir = Path(tempfile.mkdtemp(dir=output.parent, prefix=output.name + ".writing."))
            temporary = temporary_dir / "output.pdf"
            self.creator.save_pdf_with_timeout(
                pdf,
                temporary,
                self.config,
                garbage=garbage,
                deflate=True,
                clean=clean,
                deflate_fonts=True,
                linear=False,
                tag=tag,
            )
            if not temporary.is_file() or temporary.stat().st_size == 0:
                raise OSError("PDF save did not produce a nonempty file")
            os.link(temporary, output)
        finally:
            if temporary_dir is not None:
                try:
                    if temporary is not None and temporary.exists():
                        temporary.unlink()
                    temporary_dir.rmdir()
                except OSError:
                    logger.warning("Could not remove temporary PDF output directory %s", temporary_dir)

    def save_mono(self, path, garbage, clean):
        output_path = Path(path)
        report_path = output_path.with_suffix(output_path.suffix + ".reference-review.json")
        if output_path.exists() or output_path.is_symlink() or report_path.exists() or report_path.is_symlink():
            raise FileExistsError(f"Output PDF or reference report already exists: {output_path}")
        self._save(self.translated, path, garbage, clean, "mono")
        try:
            from babeldoc.reference_review import write_review

            report = write_review(path, self.config, self.reference_selected_pages, self.reference_link_findings)
            if report["reference_count"]:
                logger.warning(
                    "Reference review recorded %d entries; coverage, metadata, title translation and layout require human review. Report: %s.reference-review.json",
                    report["reference_count"],
                    path,
                )
        except Exception:
            logger.warning("Reference report failed for %s; report coverage is unverified", path, exc_info=True)

    def save_dual(self, path, garbage, clean):
        if self.dual_review_mode is None or self.dual_review_first is None:
            raise RuntimeError("Cannot save dual PDF without a confirmed output mode and page order")
        output_path = Path(path)
        report_path = output_path.with_suffix(output_path.suffix + ".reference-review.json")
        if output_path.exists() or output_path.is_symlink() or report_path.exists() or report_path.is_symlink():
            raise FileExistsError(f"Output PDF or reference report already exists: {output_path}")
        self._save(self.dual, path, garbage, clean, "dual")
        try:
            from babeldoc.reference_review import write_dual_review

            write_dual_review(
                path,
                self.config,
                self.reference_selected_pages,
                [*self.reference_link_findings, *self.dual_link_findings],
                self.dual_review_mode,
                self.dual_review_first,
            )
        except Exception:
            logger.warning("Reference report failed for %s; report coverage is unverified", path, exc_info=True)

    def make_alternating(self, first):
        self.dual_review_mode = self.dual_review_first = None
        self.dual_link_findings = []
        self.dual = None
        self.dual = self._own(
            self.creator.create_alternating_pages_dual_pdf(
                self.original,
                self.translated,
                SimpleNamespace(
                    dual_translate_first=first, input_file=self.config.input_file
                ),
            )
        )
        self.dual_review_mode = "alternating"
        self.dual_review_first = first

    def make_side_by_side(self, first, path):
        self.dual_review_mode = self.dual_review_first = None
        self.dual_link_findings = []
        self.dual = None
        self.dual = self._own(
            self.creator.create_side_by_side_dual_pdf(
                self.original,
                self.translated,
                path,
                SimpleNamespace(
                    dual_translate_first=first, input_file=self.config.input_file
                ),
            )
        )
        self.dual_link_findings = [
            {"kind": "side_by_side_links_unmapped", "page": finding["page"], "count": finding["count"]}
            for finding in getattr(self.creator, "side_by_side_link_findings", [])
            if type(finding.get("page")) is int and finding["page"] > 0
            and type(finding.get("count")) is int and finding["count"] > 0
        ]
        self.dual_review_mode = "side_by_side"
        self.dual_review_first = first

    def glossary_hook(self):
        glossary = getattr(
            self.config.shared_context_cross_split_part,
            "auto_extracted_glossary",
            None,
        )
        if self.glossary_path is None or glossary is None:
            return None
        self.glossary_path.parent.mkdir(parents=True, exist_ok=True)
        with Path(self.glossary_path).open("w", encoding="utf-8-sig") as output:
            output.write(glossary.to_csv())
        return str(self.glossary_path)

    def close(self):
        documents, self.documents = self.documents, []
        self.translated = self.original = self.dual = None
        self.dual_review_mode = self.dual_review_first = None
        for pdf in reversed(documents):
            if not pdf.is_closed:
                pdf.close()
