import hashlib
import ipaddress
import json
import socket
from pathlib import Path

import pytest

FRAGMENTS = (
    "3. Reed, C. A title that continues",
    "across pages. Journal 3, 50-60 (2022).",
)
BODY = "Ordinary body text discusses quantum sensors and laboratory measurements."


def compact(value):
    return "".join(value.split()).casefold()


@pytest.mark.parametrize("debug", [False, True])
def test_offline_cross_page_pdf_pipeline(tmp_path, monkeypatch, debug):
    pymupdf = pytest.importorskip("pymupdf")
    pytest.importorskip("babeldoc._rust_il")
    pytest.importorskip("onnxruntime")
    from babeldoc.assets import assets
    from babeldoc.assets.embedding_assets_metadata import EMBEDDING_FONT_METADATA
    from babeldoc.const import CACHE_FOLDER
    from babeldoc.format.pdf.high_level import translate
    from babeldoc.format.pdf.translation_config import TranslationConfig
    from babeldoc.format.pdf.translation_config import WatermarkOutputMode
    from babeldoc.translator.translator import BaseTranslator

    family = assets.get_font_family("zh")
    font_names = {name for names in family.values() for name in names}
    missing = [name for name in font_names if not assets.verify_file(
        CACHE_FOLDER / "fonts" / name, EMBEDDING_FONT_METADATA[name]["sha3_256"]
    )]
    model = CACHE_FOLDER / "models" / "doclayout_yolo_docstructbench_imgsz1024.onnx"
    if missing or not assets.verify_file(model, assets.DOCLAYOUT_YOLO_DOCSTRUCTBENCH_IMGSZ1024ONNX_SHA3_256):
        pytest.skip("requires locally cached, verified BabelDOC fonts and layout model")

    def blocked(*_args, **_kwargs):
        raise OSError("network access is forbidden in this offline test")

    original_connect = socket.socket.connect
    original_connect_ex = socket.socket.connect_ex
    original_getaddrinfo = socket.getaddrinfo

    def loopback(address):
        try:
            return isinstance(address, tuple) and ipaddress.ip_address(address[0]).is_loopback
        except ValueError:
            return False

    def connect(sock, address):
        return original_connect(sock, address) if loopback(address) else blocked()

    def connect_ex(sock, address):
        return original_connect_ex(sock, address) if loopback(address) else blocked()

    def getaddrinfo(host, *args, **kwargs):
        return original_getaddrinfo(host, *args, **kwargs) if loopback((host,)) else blocked()

    monkeypatch.setattr(socket.socket, "connect", connect)
    monkeypatch.setattr(socket.socket, "connect_ex", connect_ex)
    monkeypatch.setattr(socket.socket, "sendto", blocked)
    monkeypatch.setattr(socket, "getaddrinfo", getaddrinfo)
    monkeypatch.setattr(assets, "download_file", blocked)

    class RecordingTranslator(BaseTranslator):
        def __init__(self):
            self.lang_in = "en"
            self.lang_out = "zh"
            self.translate_call_count = 0
            self.translate_cache_call_count = 0
            self.inputs = []

        def do_translate(self, text, rate_limit_params=None):
            return "这是一条用于测试的中文正文。"

        def do_llm_translate(self, text, rate_limit_params=None):
            raise NotImplementedError

        def translate(self, text, ignore_cache=False, rate_limit_params=None):
            self.translate_call_count += 1
            self.inputs.append(text)
            return self.do_translate(text, rate_limit_params)

    source = tmp_path / "synthetic.pdf"
    with pymupdf.open() as document:
        first = document.new_page(width=612, height=792)
        for baseline, text in [
            (664, "1. Vale, A. Imaginary title. Journal 1, 10-20 (2020)."),
            (678, "2. Moss, B. Invented title. Journal 2, 30-40 (2021)."),
            (692, FRAGMENTS[0]),
        ]:
            first.insert_text((55, baseline), text, fontsize=10)
        second = document.new_page(width=612, height=792)
        for baseline, text in [
            (90, FRAGMENTS[1]),
            (104, "4. Lane, D. Synthetic title. Journal 4, 70-80 (2023)."),
            (200, BODY),
        ]:
            second.insert_text((55, baseline), text, fontsize=10)
        document.save(source)

    recorder = RecordingTranslator()
    config = TranslationConfig(
        translator=recorder, input_file=source, lang_in="en", lang_out="zh",
        doc_layout_model=None, output_dir=tmp_path / "output", working_dir=tmp_path / "work",
        debug=debug, no_dual=True, auto_extract_glossary=False, pool_max_workers=2,
        qps=2, remove_non_formula_lines=True, skip_scanned_detection=True,
        watermark_output_mode=WatermarkOutputMode.NoWatermark, use_rich_pbar=False,
    )
    result = translate(config)
    output = Path(result.mono_pdf_path)
    report = json.loads(output.with_suffix(".pdf.reference-review.json").read_text(encoding="utf-8"))
    assert report["output_sha256"] == hashlib.sha256(output.read_bytes()).hexdigest()
    assert report["status"] == "requires_human_review"
    for page, fragment in enumerate(FRAGMENTS, 1):
        records = [row for row in report["references"] if compact(fragment) == compact(row["source"])]
        assert len(records) == 1
        assert records[0]["output_page"] == page
        assert not any(compact(fragment) in compact(value) for value in recorder.inputs)
    assert any(compact(BODY) in compact(value) for value in recorder.inputs)
    assert not any(compact(BODY) in compact(row["source"]) for row in report["references"])
