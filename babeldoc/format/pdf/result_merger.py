import concurrent.futures
import logging
import os
import tempfile
from contextlib import ExitStack
from pathlib import Path

from pymupdf import Document

from babeldoc.format.pdf.document_il.backend.pdf_creater import PDFCreater
from babeldoc.format.pdf.translation_config import TranslateResult
from babeldoc.format.pdf.translation_config import TranslationConfig
from babeldoc.format.pdf.translation_config import WatermarkOutputMode

logger = logging.getLogger(__name__)


def track_new_output(rollback, path):
    """Undo only files this batch created, never a concurrent replacement."""
    if rollback is None:
        return
    identity = path.lstat()

    def remove():
        if path.exists() and os.path.samestat(identity, path.lstat()):
            path.unlink()

    rollback.callback(remove)


class ResultMerger:
    """Handles merging of split translation results"""

    def __init__(self, translation_config: TranslationConfig):
        self.config = translation_config
        self._rollback = None

    def merge_results(
        self, results: dict[int, TranslateResult | None]
    ) -> TranslateResult:
        """Merge multiple translation results into one"""
        if not results:
            raise ValueError("No results to merge")

        basename = Path(self.config.input_file).stem
        debug_suffix = ".debug" if self.config.debug else ""

        mono_file_name = f"{basename}{debug_suffix}.{self.config.lang_out}.mono.pdf"
        dual_file_name = f"{basename}{debug_suffix}.{self.config.lang_out}.dual.pdf"

        debug_suffix += ".no_watermark"

        mono_file_name_no_watermark = (
            f"{basename}{debug_suffix}.{self.config.lang_out}.mono.pdf"
        )
        dual_file_name_no_watermark = (
            f"{basename}{debug_suffix}.{self.config.lang_out}.dual.pdf"
        )
        results = {k: v for k, v in results.items() if v is not None}
        if not results:
            raise ValueError("No results to merge")
        sorted_results = dict(sorted(results.items()))

        separate_outputs = (
            getattr(self.config, "watermark_output_mode", None)
            == WatermarkOutputMode.Both
            and not getattr(self.config, "only_parse_generate_pdf", False)
        ) or any(
            r.dual_pdf_path != r.no_watermark_dual_pdf_path
            or r.mono_pdf_path != r.no_watermark_mono_pdf_path
            for r in results.values()
        )

        plans = []
        aliases = {}
        for enabled, attribute, no_watermark_attribute, filename, no_watermark_filename, kind in (
            (
                not self.config.no_mono,
                "mono_pdf_path",
                "no_watermark_mono_pdf_path",
                mono_file_name,
                mono_file_name_no_watermark,
                "mono",
            ),
            (
                not self.config.no_dual,
                "dual_pdf_path",
                "no_watermark_dual_pdf_path",
                dual_file_name,
                dual_file_name_no_watermark,
                "dual",
            ),
        ):
            if not enabled:
                continue
            paths = []
            for index, result in sorted_results.items():
                path = getattr(result, attribute)
                if not path:
                    raise OSError(f"missing {attribute} for part {index}")
                paths.append(path)
            if not separate_outputs:
                mode = getattr(self.config, "watermark_output_mode", None)
                single_plain_output = mode == WatermarkOutputMode.NoWatermark or (
                    mode == WatermarkOutputMode.Both
                    and getattr(self.config, "only_parse_generate_pdf", False)
                )
                selected_name = no_watermark_filename if single_plain_output else filename
                plans.append((attribute, paths, selected_name, f"merged_{kind}"))
                aliases[no_watermark_attribute] = attribute
            else:
                no_watermark_paths = []
                for index, result in sorted_results.items():
                    path = getattr(result, no_watermark_attribute)
                    if not path:
                        raise OSError(
                            f"missing {no_watermark_attribute} for part {index}"
                        )
                    no_watermark_paths.append(path)
                plans.append((attribute, paths, filename, f"merged_{kind}"))
                plans.append(
                    (
                        no_watermark_attribute,
                        no_watermark_paths,
                        no_watermark_filename,
                        f"merged_no_watermark_{kind}",
                    )
                )

        if hasattr(self.config, "get_output_file_path"):
            for _, _, filename, _ in plans:
                output_path = Path(self.config.get_output_file_path(filename))
                report_path = output_path.with_suffix(
                    output_path.suffix + ".reference-review.json"
                )
                if (
                    output_path.exists()
                    or output_path.is_symlink()
                    or report_path.exists()
                    or report_path.is_symlink()
                ):
                    raise FileExistsError(
                        f"Output PDF or reference report already exists: {output_path}"
                    )

        merged_paths = {}
        with ExitStack() as rollback:
            self._rollback = rollback
            try:
                for attribute, paths, filename, tag in plans:
                    merged_path = self._merge_pdfs(paths, filename, tag=tag)
                    if not merged_path:
                        raise OSError(f"failed to merge {attribute}")
                    merged_paths[attribute] = merged_path
            finally:
                self._rollback = None
            rollback.pop_all()
        for attribute, original in aliases.items():
            merged_paths[attribute] = merged_paths[original]

        auto_extracted_glossary_path = None
        if (
            self.config.save_auto_extracted_glossary
            and self.config.shared_context_cross_split_part.auto_extracted_glossary
        ):
            auto_extracted_glossary_path = self.config.get_output_file_path(
                f"{basename}{debug_suffix}.{self.config.lang_out}.glossary.csv"
            )
            with auto_extracted_glossary_path.open("w", encoding="utf-8-sig") as f:
                logger.info(
                    f"save auto extracted glossary to {auto_extracted_glossary_path}"
                )
                f.write(
                    self.config.shared_context_cross_split_part.auto_extracted_glossary.to_csv()
                )

        # Create merged result
        merged_result = TranslateResult(
            mono_pdf_path=merged_paths.get("mono_pdf_path"),
            dual_pdf_path=merged_paths.get("dual_pdf_path"),
            auto_extracted_glossary_path=auto_extracted_glossary_path,
        )
        merged_result.no_watermark_mono_pdf_path = merged_paths.get(
            "no_watermark_mono_pdf_path"
        )
        merged_result.no_watermark_dual_pdf_path = merged_paths.get(
            "no_watermark_dual_pdf_path"
        )

        # Calculate total time
        total_time = sum(
            r.total_seconds
            for r in results.values()
            if getattr(r, "total_seconds", None) is not None
        )
        merged_result.total_seconds = total_time

        return merged_result

    def _merge_pdfs(
        self, pdf_paths: list[str | Path], output_name: str, tag: str
    ) -> Path | None:
        """Merge multiple PDF files into one"""
        if not pdf_paths:
            return None

        output_path = Path(self.config.get_output_file_path(output_name))
        report_path = output_path.with_suffix(
            output_path.suffix + ".reference-review.json"
        )
        if (
            output_path.exists()
            or output_path.is_symlink()
            or report_path.exists()
            or report_path.is_symlink()
        ):
            raise FileExistsError(
                f"Output PDF or reference report already exists: {output_path}"
            )
        merged_doc = Document()

        for pdf_path in pdf_paths:
            doc = Document(str(pdf_path))
            merged_doc.insert_pdf(doc)

        merged_doc = PDFCreater.subset_fonts_in_subprocess(
            merged_doc, self.config, tag=tag
        )
        temporary_dir = None
        temporary = None
        try:
            temporary_dir = Path(
                tempfile.mkdtemp(
                    dir=output_path.parent, prefix=output_path.name + ".writing."
                )
            )
            temporary = temporary_dir / "output.pdf"
            PDFCreater.save_pdf_with_timeout(
                merged_doc, str(temporary), translation_config=self.config, tag=tag
            )
            if not temporary.is_file() or temporary.stat().st_size == 0:
                raise OSError("PDF save did not produce a nonempty file")
            os.link(temporary, output_path)
            track_new_output(self._rollback, output_path)
        finally:
            if temporary_dir is not None:
                try:
                    if temporary is not None and temporary.exists():
                        temporary.unlink()
                    temporary_dir.rmdir()
                except OSError:
                    logger.warning(
                        "Could not remove temporary PDF output directory %s",
                        temporary_dir,
                    )

        try:
            from babeldoc.reference_review import merge_reference_reviews

            report = merge_reference_reviews(output_path, pdf_paths)
            if report is None:
                logger.warning(
                    "No verified merged reference report is available for %s",
                    output_path,
                )
            else:
                track_new_output(self._rollback, report_path)
                logger.info(
                    "Reference report merge returned a result for %s; consult its status",
                    output_path,
                )
        except concurrent.futures.CancelledError:
            raise
        except Exception:
            if report_path.exists() or report_path.is_symlink():
                raise
            logger.warning(
                "Reference report merge failed for %s; report coverage is unverified",
                output_path,
                exc_info=True,
            )

        return output_path
