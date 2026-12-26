import json
from pathlib import Path
from types import SimpleNamespace

import pytest

from babeldoc.format.pdf.document_il import il_version_1 as il
from babeldoc.rust_run_context import PriorityServiceDispatcher
from babeldoc.rust_translation_service import RustTranslatorService


class RecordingTranslator:
    def __init__(self):
        self.inputs = []

    def do_llm_translate(self, value):
        raise NotImplementedError

    def get_formular_placeholder(self, value):
        return ("{v1}", r"\{v\d+\}")

    def get_rich_text_left_placeholder(self, value):
        return ("<b>", r"<b>")

    def get_rich_text_right_placeholder(self, value):
        return ("</b>", r"</b>")

    def translate(self, text, rate_limit_params=None):
        self.inputs.append(text)
        return "Translated ordinary body text."


class Monitor:
    def stage_start(self, name, total):
        return self

    def __enter__(self):
        return self

    def __exit__(self, *args):
        pass

    def advance(self, count):
        pass


def paragraph(text, label, identifier):
    return il.PdfParagraph(
        box=il.Box(x=20, y=50, x2=480, y2=70), unicode=text,
        layout_label=label, debug_id=identifier,
        pdf_paragraph_composition=[il.PdfParagraphComposition(
            pdf_character=il.PdfCharacter(char_unicode=text),
        )],
    )


def test_ordinary_translation_skips_manually_marked_cross_page_fragments(tmp_path):
    native = pytest.importorskip("babeldoc._rust_il")
    font = Path("C:/Windows/Fonts/arial.ttf")
    if not font.exists():
        font = Path("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf")
    if not font.exists():
        pytest.skip("requires an installed local font")

    fragments = ["3. Reed, C. A title that continues", "across pages. Journal 3, 50-60 (2022)."]
    body = "Ordinary body text discusses quantum sensors."
    source = il.Document(page=[
        il.Page(pdf_paragraph=[paragraph(fragments[0], "bibliography_unverified", "ref-1")]),
        il.Page(pdf_paragraph=[paragraph(fragments[1], "bibliography_unverified", "ref-2"),
                               paragraph(body, "plain text", "body")]),
    ], total_pages=2)
    document = native.transfer_document(source)
    mapper = native.font_mapper_handle(
        json.dumps({"normal": [], "script": [], "fallback": [], "base": ["local"]}),
        json.dumps({"local": str(font)}), None,
    )
    config = SimpleNamespace(
        disable_rich_text_translate=True, min_text_length=1, pool_max_workers=1,
        lang_out="Chinese", auto_extract_glossary=False, debug=False, working_dir=None,
        get_working_file_path=lambda name: tmp_path / name,
    )
    translator = RecordingTranslator()
    service = RustTranslatorService(translator, config)
    dispatcher = PriorityServiceDispatcher(service, 1)
    try:
        document.translate_paragraphs(config, native.SharedContextCrossSplitPart([]), mapper,
                                      dispatcher, service, native.CancelFlag(), Monitor())
    finally:
        dispatcher.close()
    assert body in translator.inputs
    assert all(fragment not in text for fragment in fragments for text in translator.inputs)
    assert {record["source"] for record in config.reference_review_records.values()} == set(fragments)
