"""Live through the user's own Claude Code CLI, with speech recognized on this
computer (live/claude_code.py). Offline: a scripted provider stands in for the
CLI and a scripted recognizer for the speech model; tones stand in for speech."""

import array
import asyncio
import math
from io import BytesIO

import pytest
from PIL import Image

from freefall.audio import local_speech
from freefall.config import Config
from freefall.live import claude_code as cc
from freefall.live import make_backend
from freefall.live.agent import TOOLS
from freefall.providers.base import ProviderError
from freefall.server.session import Session
from freefall.types import Frame

FIXTURE = [
    dict(role="AXTextField", placeholder="Search", id="search-field", x=907, y=558, w=259, h=20),
    dict(role="AXButton", label="Search", id="search-button", x=1172, y=558, w=57, h=20),
]


def tone(seconds, amp=0.3, rate=24000):
    n = int(seconds * rate)
    return array.array("h", (int(amp * 32767 * math.sin(2 * math.pi * 220 * i / rate)) for i in range(n))).tobytes()


def silence(seconds, rate=24000):
    return b"\0" * (int(seconds * rate) * 2)


def jpeg(w=1280, h=831):
    b = BytesIO()
    Image.new("RGB", (w, h), "black").save(b, "JPEG")
    return b.getvalue()


class Scripted:
    """The provider: one scripted reply per step; records what each step was sent."""

    def __init__(self, *replies, delay=0.0):
        self.replies = list(replies)
        self.delay = delay
        self.steps: list[dict] = []
        self.timing = None

    async def stream(self, messages, *, images=(), tools=(), max_tokens=800):
        self.steps.append({"messages": [(m.role, m.content) for m in messages], "images": len(images)})
        if self.delay:
            await asyncio.sleep(self.delay)
        yield self.replies.pop(0) if self.replies else "SILENT"


class Recognizer:
    """The speech model: one scripted transcript per utterance."""

    def __init__(self, *texts):
        self.texts = list(texts)
        self.heard: list[int] = []

    async def transcribe(self, pcm, rate):
        self.heard.append(len(pcm))
        return self.texts.pop(0) if self.texts else ""


def backend(provider, stt, **kw):
    return cc.ClaudeCodeLiveBackend("test", Config(), provider=provider, stt=stt, **kw)


async def say(b, seconds=0.6):
    """One utterance, sent like a client microphone (40 ms chunks)."""
    for chunk in (tone(seconds), silence(0.7)):
        for i in range(0, len(chunk), 1920):
            await b.send_audio(chunk[i : i + 1920], 24000)
    await asyncio.sleep(0)


async def collect(b, until, timeout=3.0):
    """Events until `until(events)` is true."""
    out = []
    async with asyncio.timeout(timeout):
        while not until(out):
            out.append(await b.q.get())
    return out


def kinds(events):
    return [e.kind for e in events]


def test_parse_reply_reads_tool_lines_text_and_markers():
    tools = ["act", "say"]
    calls, said, marker = cc.parse_reply('TOOL act {"lines": ["click @\\"Apply\\""]}\nHecho.', tools)
    assert calls == [("act", {"lines": ['click @"Apply"']})] and said == "Hecho." and marker == ""
    assert cc.parse_reply("SILENT", tools) == ([], "", "silent")
    assert cc.parse_reply("`LOOK`", tools) == ([], "", "look")
    # A tool it was not given, bad JSON and a fifth call never run.
    assert cc.parse_reply("TOOL check {}\nTOOL act {oops}\nTOOL shell {}", tools)[0] == []
    many = "\n".join('TOOL say {"text": "x"}' for _ in range(9))
    assert len(cc.parse_reply(many, tools)[0]) == cc.MAX_CALLS


def test_an_instruction_goes_with_the_screen_and_tool_results_bring_the_next_step():
    async def run():
        p = Scripted('TOOL act {"lines": ["click @\\"Search button\\""]}', "Hecho.")
        b = backend(p, Recognizer("click the search button"))
        await b.connect("SYSTEM", TOOLS)
        await b.send_frame(Frame(jpeg(), 1280, 831, 0.0, seq=1))
        await say(b)
        evs = await collect(b, lambda e: "tool_call" in kinds(e))
        call = next(e for e in evs if e.kind == "tool_call")
        await b.send_tool_result(call.call_id, "act", {"ok": True, "done": ["click 1200 568 (ok)"]})
        evs += await collect(b, lambda e: "turn_complete" in kinds(e))
        return p, evs, call

    p, evs, call = asyncio.run(run())
    assert kinds(evs)[:3] == ["activity", "activity", "transcript_in"]
    assert call.name == "act" and call.args == {"lines": ['click @"Search button"']}
    assert [s["images"] for s in p.steps] == [1, 1]  # an instruction, then its result: both see the screen
    assert p.steps[0]["messages"][0][0] == "system" and "SILENT" in p.steps[0]["messages"][0][1]
    assert any("[the user said] click the search button" in c for _, c in p.steps[0]["messages"])
    assert any("[result of act]" in c for _, c in p.steps[1]["messages"])
    assert [e.text for e in evs if e.kind == "transcript_out"] == ["Hecho."]


def test_talk_that_is_no_instruction_is_judged_without_the_screen():
    async def run():
        p = Scripted("SILENT", "LOOK", "It says Fixture.")
        b = backend(p, Recognizer("so then I told her it was fine", "what does that window say"))
        await b.connect("SYSTEM", TOOLS)
        await b.send_frame(Frame(jpeg(), 1280, 831, 0.0, seq=1))
        await say(b)
        first = await collect(b, lambda e: "turn_complete" in kinds(e))
        await say(b)
        second = await collect(b, lambda e: "turn_complete" in kinds(e))
        return p, b, first, second

    p, b, first, second = asyncio.run(run())
    # Background talk: one step, no screenshot, nothing shown, nothing run.
    assert p.steps[0]["images"] == 0 and "tool_call" not in kinds(first) and "transcript_out" not in kinds(first)
    # A question: no screenshot until the model asks to look.
    assert [s["images"] for s in p.steps[1:]] == [0, 1]
    assert [e.text for e in second if e.kind == "transcript_out"] == ["It says Fixture."]
    assert b.frames_to_model == 1 and b.steps == 3


def test_nothing_is_sent_while_nobody_speaks_and_audio_never_reaches_the_model():
    async def run():
        p = Scripted()
        r = Recognizer()
        b = backend(p, r)
        await b.connect("SYSTEM", TOOLS)
        for n in range(1, 30):
            await b.send_frame(Frame(jpeg(), 1280, 831, float(n), seq=n))
            await b.send_audio(silence(0.04), 24000)
        await asyncio.sleep(0.05)
        return p, r, b

    p, r, b = asyncio.run(run())
    assert p.steps == [] and r.heard == [] and b.frames_to_model == 0 and b.q.empty()


def test_a_spoken_stop_takes_no_model_step():
    async def run():
        p = Scripted()
        b = backend(p, Recognizer("stop"))
        await b.connect("SYSTEM", TOOLS)
        await say(b, 0.4)
        evs = await collect(b, lambda e: "transcript_in" in kinds(e))
        await asyncio.sleep(0.05)
        return p, evs

    p, evs = asyncio.run(run())
    assert evs[-1].text == "stop" and evs[-1].final and p.steps == []


def test_talking_over_work_drops_the_step_and_the_new_words_win():
    async def run():
        p = Scripted('TOOL act {"lines": ["click @\\"Search button\\""]}', 'TOOL say {"text": "ok"}')
        b = backend(p, Recognizer("click the search button", "no, open the other one"))
        await b.connect("SYSTEM", TOOLS)
        await b.send_frame(Frame(jpeg(), 1280, 831, 0.0, seq=1))
        await say(b)
        evs = await collect(b, lambda e: "tool_call" in kinds(e))
        call = next(e for e in evs if e.kind == "tool_call")
        # The user talks while the click is still running: LiveAgent answers
        # the call as talked over. That answer must not start a step by itself.
        for i in range(0, 9600 * 2, 1920):
            await b.send_audio(tone(0.4)[i : i + 1920], 24000)
        await b.send_tool_result(call.call_id, "act", {"ok": False, "error": "stopped: the user started talking over you"})
        await asyncio.sleep(0.05)
        steps_mid = len(p.steps)
        for i in range(0, len(silence(0.7)), 1920):
            await b.send_audio(silence(0.7)[i : i + 1920], 24000)
        evs += await collect(b, lambda e: "tool_call" in kinds(e))
        return p, steps_mid

    p, steps_mid = asyncio.run(run())
    assert steps_mid == 1 and len(p.steps) == 2
    said = [c for _, c in p.steps[1]["messages"] if "[the user said]" in c]
    assert said[-1].endswith("no, open the other one") and p.steps[1]["images"] == 1
    # The model is told its work was interrupted and what became of the call.
    texts = [c for _, c in p.steps[1]["messages"]]
    assert any("interrupted what you were doing" in c for c in texts)
    assert any("[result of act]" in c and "talking over you" in c for c in texts)


def test_an_answer_that_comes_after_the_user_moved_on_is_noted_and_starts_nothing():
    async def run():
        p = Scripted('TOOL act {"lines": ["click @\\"Search button\\""]}', "Vale.")
        b = backend(p, Recognizer("click the search button", "open the other one instead"))
        await b.connect("SYSTEM", TOOLS)
        await say(b)
        evs = await collect(b, lambda e: "tool_call" in kinds(e))
        call = next(e for e in evs if e.kind == "tool_call")
        await say(b, 0.4)  # the user speaks again before the call has answered
        await collect(b, lambda e: "turn_complete" in kinds(e))
        steps = len(p.steps)
        await b.send_tool_result(call.call_id, "act", {"ok": False, "error": "stopped by the user"})
        await asyncio.sleep(0.05)
        return p, b, steps

    p, b, steps = asyncio.run(run())
    assert steps == 2 and len(p.steps) == 2 and not b.stale and not b.pending
    assert "[result of act]" in b.history[-1].content


def test_a_noise_that_interrupts_work_lets_the_model_pick_it_up_again():
    async def run():
        p = Scripted('TOOL act {"lines": ["click @\\"Search button\\""]}', 'TOOL act {"lines": ["press enter"]}')
        b = backend(p, Recognizer("click the search button", "[BLANK_AUDIO]"))
        await b.connect("SYSTEM", TOOLS)
        await b.send_frame(Frame(jpeg(), 1280, 831, 0.0, seq=1))
        await say(b)
        evs = await collect(b, lambda e: "tool_call" in kinds(e))
        call = next(e for e in evs if e.kind == "tool_call")
        await say(b, 0.3)  # a cough while the call runs
        await b.send_tool_result(call.call_id, "act", {"ok": False, "error": "stopped: the user started talking over you"})
        evs += await collect(b, lambda e: "tool_call" in kinds(e))
        return p

    p = asyncio.run(run())
    assert any("A noise interrupted you" in c for _, c in p.steps[1]["messages"])


def test_a_provider_error_is_shown_and_the_session_stays_open():
    class Broken(Scripted):
        async def stream(self, messages, *, images=(), tools=(), max_tokens=800):
            raise ProviderError("Claude Code is not signed in. Run `claude` once.")
            yield ""

    async def run():
        b = backend(Broken(), Recognizer("click the search button"))
        await b.connect("SYSTEM", TOOLS)
        await say(b)
        return await collect(b, lambda e: "turn_complete" in kinds(e)), b

    evs, b = asyncio.run(run())
    assert "error" in kinds(evs) and "not signed in" in next(e.text for e in evs if e.kind == "transcript_out")
    assert "closed" not in kinds(evs) and not b.closed


def test_live_does_not_start_without_a_speech_model_on_this_computer(monkeypatch):
    monkeypatch.setattr(local_speech, "downloaded", lambda exclude="": None)
    monkeypatch.setattr(cc.claude_code, "find_claude", lambda config=None: "/usr/local/bin/claude")
    b = make_backend("claude-code:claude-opus-5-5", Config(stt="openai:gpt-4o-mini-transcribe"))
    assert isinstance(b, cc.ClaudeCodeLiveBackend) and b.name == "claude-code:claude-opus-5-5"
    with pytest.raises(ProviderError, match="speech model on this computer"):
        asyncio.run(b.connect("SYSTEM", TOOLS))


def test_a_hosted_speech_service_is_never_the_recognizer(monkeypatch):
    monkeypatch.setattr(local_speech, "downloaded", lambda exclude="": "parakeet:v3")
    monkeypatch.setattr(local_speech, "installed", lambda spec: spec == "parakeet:v3")
    # Even with a hosted service configured (and its key set), Live listens with the local model.
    monkeypatch.setenv("OPENAI_API_KEY", "synthetic-key")
    assert cc.speech_model(Config(stt="openai:gpt-4o-mini-transcribe")) == "parakeet:v3"
    assert cc.speech_model(Config(stt="parakeet:v3")) == "parakeet:v3"


def local_session(monkeypatch, provider, stt, **cfg):  # cfg: Config fields, e.g. speech="parakeet:v3"
    made = []

    def create(model, config, silence_ms=500, **kw):
        b = cc.ClaudeCodeLiveBackend(model, config, silence_ms=silence_ms, provider=provider, stt=stt)
        made.append(b)
        return b

    monkeypatch.setattr(cc, "create", create)
    if "speech" in cfg:
        cfg["stt"] = cfg.pop("speech")
    c = Config(provider="fake:scripted", decider="local", grounder="", live_provider="claude-code:test", **cfg)
    s = Session(c)
    s.capabilities = {"ax.query"}
    s.ring.push(Frame(jpeg(), 1280, 831, s.clock.now()))

    async def ax_query():
        return FIXTURE

    s.ax_query = ax_query
    return s, made


def test_end_to_end_through_the_session_the_agent_and_the_safety_path(monkeypatch):
    p = Scripted('TOOL act {"lines": ["click @\\"Search button\\""]}', "Hecho.")
    s, made = local_session(monkeypatch, p, Recognizer("click the search button"))

    async def run():
        # The app asks for its own default model: the brain's config wins.
        await s.live_start("gemini-live:gemini-live-1")
        assert s.live.backend is made[0] and s.live.duplex
        for chunk in (tone(0.6), silence(0.7)):
            for i in range(0, len(chunk), 1920):
                s.media(bytes([2]) + b"\0" * 12 + chunk[i : i + 1920])
            await asyncio.sleep(0.05)
        for _ in range(100):
            if len(p.steps) >= 2 and not p.replies:
                break
            await asyncio.sleep(0.05)
        await asyncio.sleep(0.1)
        calls, trace = list(s.live.metrics.tool_calls), list(s.live.trace)
        await s.live_stop()
        return calls, trace

    calls, trace = asyncio.run(run())
    assert [c["name"] for c in calls] == ["act"] and calls[0]["ok"]
    result = next(t["result"] for t in trace if t.get("tool") == "act")
    assert result["done"][0].startswith("click 1200 568")  # the Search button's centre, from the accessibility tree
    assert any(t.get("user") == "click the search button" for t in trace)
    assert any(t.get("agent") == "Hecho." for t in trace)


def test_a_spoken_stop_stops_through_the_agent(monkeypatch):
    p = Scripted()
    s, _ = local_session(monkeypatch, p, Recognizer("stop"))

    async def run():
        await s.live_start()
        for chunk in (tone(0.4), silence(0.7)):
            for i in range(0, len(chunk), 1920):
                s.media(bytes([2]) + b"\0" * 12 + chunk[i : i + 1920])
            await asyncio.sleep(0.05)
        for _ in range(60):
            if s.live.heard_stop:
                break
            await asyncio.sleep(0.05)
        heard = s.live.heard_stop
        await s.live_stop()
        return heard

    assert asyncio.run(run()) and p.steps == []


def test_voice_kept_on_this_computer_still_refuses_a_streaming_live_model(monkeypatch):
    monkeypatch.setattr(local_speech, "installed", lambda spec: True)
    monkeypatch.setattr(local_speech, "problem", lambda spec: None)

    async def refused():
        c = Config(provider="fake:scripted", decider="local", stt="parakeet:v3", live_provider="gemini-live:gemini-live-1")
        s = Session(c)
        s.ring.push(Frame(jpeg(), 1280, 831, s.clock.now()))
        with pytest.raises(ValueError, match="voice stays on this Mac"):
            await s.live_start()
        return s.live

    assert asyncio.run(refused()) is None

    # The same setting with Claude Code as the Live model: nothing is streamed, so it starts.
    s, made = local_session(monkeypatch, Scripted(), Recognizer(), speech="parakeet:v3")

    async def allowed():
        await s.live_start("gemini-live:gemini-live-1")
        on = s.live is not None
        await s.live_stop()
        return on

    assert asyncio.run(allowed()) and made


def test_over_the_wire_the_apps_default_model_becomes_claude_code(monkeypatch):
    """Real WebSocket frames, as the app sends them: session.create from the
    app that owns the brain, live.start naming the app's own default model,
    microphone audio as media frames."""
    import json

    from ws_test_server import APP_OWNER_TOKEN, owner_fields, socket_dir, ws_connection

    from freefall.server import Hub
    from freefall.server.session import HEADER

    p = Scripted('TOOL say {"text": "hola"}', "SILENT")

    def create(model, config, silence_ms=500, **kw):
        return cc.ClaudeCodeLiveBackend(model, config, silence_ms=silence_ms, provider=p, stt=Recognizer("say hello"))

    monkeypatch.setattr(cc, "create", create)

    async def send(ws, kind, **data):
        await ws.send(json.dumps(dict(type=kind, data=data)))

    async def until(ws, kind, **fields):
        async with asyncio.timeout(5):
            while True:
                event = json.loads(await ws.recv())
                assert event["type"] != "computer.commands", event  # nothing acts in this test
                if event["type"] == kind and fields.items() <= event["data"].items():
                    return event["data"]

    async def run():
        cfg = Config(provider="fake", decider="fake", stt="fake:search", live_provider="claude-code:test")
        hub = Hub(cfg, owner_token=APP_OWNER_TOKEN)
        with socket_dir() as tmp:
            async with ws_connection(hub.websocket, tmp + "/ws") as ws:
                await send(ws, "session.create", mode="dry-run", modes=["dry-run"], **owner_fields(APP_OWNER_TOKEN))
                await until(ws, "session.created", brain="freefall/0.2")
                buf = BytesIO()
                Image.new("RGB", (128, 96), "white").save(buf, "JPEG")
                await ws.send(HEADER.pack(1, 0.5, 17) + buf.getvalue())
                await send(ws, "live.start", provider="gemini-live:gemini-live-1")
                state = await until(ws, "live.state", on=True)
                n = 0
                for chunk in (tone(0.6), silence(0.7)):
                    for i in range(0, len(chunk), 1920):
                        n += 1
                        await ws.send(HEADER.pack(2, 0.5 + n * 0.04, n) + chunk[i : i + 1920])
                heard = await until(ws, "live.transcript", role="user", final=True)
                said = await until(ws, "say")
                await send(ws, "live.stop")
                off = await until(ws, "live.state", on=False)
                return state, heard, said, off

    state, heard, said, off = asyncio.run(run())
    assert state["provider"] == "claude-code:test" and off["provider"] == "claude-code:test"
    assert heard["text"] == "say hello" and said["text"] == "hola"
    assert p.steps[0]["images"] == 0  # "say hello" is no instruction to act: judged without the screen
