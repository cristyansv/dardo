"""`local_stt` and Cohere Transcribe 2 Nano (local changes, not upstream)."""

import hashlib
import shutil
import subprocess
import wave
from pathlib import Path

import pytest

from freefall.audio import local_speech as ls
from freefall.config import Config
from freefall.live import claude_code as cc

COHERE = "cohere:transcribe-2-nano"


def test_cohere_nano_is_listed_last_so_nothing_picks_it_by_itself():
    assert list(ls.MODELS)[-1] == COHERE and list(ls.MODELS)[0] == "parakeet:v3"
    m = ls.MODELS[COHERE]
    assert m.kind == "cohere-transcribe-2" and "es" in m.languages
    assert sum(size for _, size, _ in m.files.values()) == 482_252_000 or 480e6 < sum(s for _, s, _ in m.files.values()) < 485e6


def test_the_preferred_model_only_when_it_can_run_here(monkeypatch):
    ready = {"parakeet:v3", COHERE}
    monkeypatch.setattr(ls, "problem", lambda spec: None if spec in ready else "missing")
    assert ls.downloaded() == "parakeet:v3"  # unchanged: the usual order
    assert ls.preferred(COHERE) == COHERE
    assert ls.preferred(COHERE, exclude=COHERE) is None
    assert ls.preferred("whisper:turbo") is None  # not on this computer
    assert ls.preferred("openai:gpt-4o-mini-transcribe") is None  # never a hosted service
    assert ls.preferred("") is None


def test_push_to_talk_falls_back_to_local_stt_first(monkeypatch):
    import asyncio

    from freefall.server.session import Session

    asked = []

    class STT:
        def __init__(self, spec):
            self.spec = spec

        async def transcribe(self, pcm, rate):
            asked.append(self.spec)
            if self.spec.startswith("openai"):
                raise RuntimeError("no key")
            return "abre safari"

    monkeypatch.setattr("freefall.server.session.make_stt", lambda spec, cfg: STT(spec))
    monkeypatch.setattr(ls, "problem", lambda spec: None)
    for local_stt, used in (("", "parakeet:v3"), (COHERE, COHERE)):
        asked.clear()
        s = Session(Config(provider="fake", decider="local", stt="openai:gpt-4o-mini-transcribe", local_stt=local_stt))
        assert asyncio.run(s.transcribe(b"\0" * 4800)) == "abre safari" and asked == ["openai:gpt-4o-mini-transcribe", used]


def test_live_listens_with_local_stt_when_it_is_downloaded(monkeypatch):
    monkeypatch.setattr(ls, "installed", lambda spec: spec in {"parakeet:v3", COHERE})
    monkeypatch.setattr(ls, "problem", lambda spec: None)
    assert cc.speech_model(Config(local_stt=COHERE)) == COHERE
    assert cc.speech_model(Config()) == "parakeet:v3"
    monkeypatch.setattr(ls, "installed", lambda spec: spec == "parakeet:v3")
    assert cc.speech_model(Config(local_stt=COHERE)) == "parakeet:v3"  # not downloaded: the one that is


def test_install_writes_files_kept_in_subfolders(tmp_path, monkeypatch):
    data = b"onnx graph"
    nested = ls.LocalModel(
        "nested", "x/y", "0" * 40, {"enc/model.onnx": ("enc/model.onnx", len(data), hashlib.sha256(data).hexdigest())},
        "cohere-transcribe-2", "int4",
    )
    monkeypatch.setitem(ls.MODELS, "test:nested", nested)
    monkeypatch.setenv("FREEFALL_MODELS_DIR", str(tmp_path / "models"))
    copy = tmp_path / "other" / "nested" / "enc"
    copy.mkdir(parents=True)
    (copy / "model.onnx").write_bytes(data)
    folder = ls.install("test:nested", copies=[tmp_path / "other"])
    assert (folder / "enc" / "model.onnx").read_bytes() == data and ls.installed("test:nested")


REAL_MODELS = Path.home() / "Library/Application Support/Freefall/models"


@pytest.mark.skipif(shutil.which("say") is None, reason="needs the Mac's voices")
def test_cohere_nano_transcribes_spanish(tmp_path, monkeypatch):
    # The other tests never see the real models folder (conftest.py); this one
    # looks there on purpose, and is skipped where the model was never installed.
    monkeypatch.setenv("FREEFALL_MODELS_DIR", str(REAL_MODELS))
    if not ls.installed(COHERE) or ls.problem(COHERE) is not None:
        pytest.skip("Cohere Nano is not on this computer")
    aiff, wav_path = tmp_path / "t.aiff", tmp_path / "t.wav"
    subprocess.run(["say", "-v", "Mónica", "-o", str(aiff), "Cierra esta ventana"], check=True)
    subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", str(aiff), "-ac", "1", "-ar", "24000", "-c:a", "pcm_s16le", str(wav_path)],
                   check=True)
    with wave.open(str(wav_path)) as w:
        pcm = w.readframes(w.getnframes())
    text = ls.Model(COHERE).transcribe(pcm, 24000, "es")
    assert "ventana" in text.lower(), text


def test_live_warms_the_speech_model_when_it_starts(monkeypatch):
    import asyncio

    calls = []

    class Recognizer:
        async def transcribe(self, pcm, rate):
            calls.append((len(pcm), rate))
            return "ruido"

    monkeypatch.setattr(cc, "speech_model", lambda config: "parakeet:v3")
    monkeypatch.setattr(ls, "problem", lambda spec: None)
    monkeypatch.setattr(cc, "make_stt", lambda spec, config: Recognizer())

    class Steps:
        async def stream(self, *a, **k):
            yield "SILENT"

    async def run():
        b = cc.ClaudeCodeLiveBackend("test", Config(), provider=Steps())
        await b.connect("SYSTEM", [])
        await asyncio.wait_for(b.warmup, 1)
        q = b.q.qsize()
        await b.close()
        return b, q

    b, queued = asyncio.run(run())
    assert calls == [(48000, 24000)] and b.warm_s is not None
    assert queued == 0  # nothing reaches the session from the warm-up
