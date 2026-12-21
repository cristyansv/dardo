"""Live on a Claude plan: speech is recognized on this computer, and the model
is the user's own Claude Code CLI (providers/claude_code.py). Local change,
not upstream.

    mic PCM ─> EnergyVAD ─> speech model on this computer (Parakeet...) ─> words
    newest screen frame (kept here, sent only with a model step)
    words + frame ─> `claude -p` (one process per step, no tools) ─> TOOL lines
    TOOL lines ─> LiveAgent tools ─> safety gate ─> the client

What leaves this computer, and what does not:

- The microphone audio never leaves it. It is transcribed by a speech model
  downloaded on this computer; no hosted speech service is ever used here, and
  with no such model Live does not start.
- The words go to the Claude model, as a typed or push-to-talk request does.
  The microphone is open, so words not meant for Freefall can be among them:
  the model answers SILENT to those and nothing happens.
- A screenshot goes with a step only when the words look like an instruction
  (the offline check in decide/local.py), when the model asks to look (LOOK),
  or when it is working with tools. Nothing is sent while nobody speaks.

Interruptions are the full-duplex ones in LiveAgent (`full_duplex`): talking
stops the tool calls that are running, and a spoken "stop" stops everything
until the user speaks again. A step the model is still writing is dropped too.
"""

from __future__ import annotations

import asyncio
import json
import re
import time
from typing import AsyncIterator, Sequence

from ..audio import local_speech
from ..audio.stt import make_stt
from ..audio.utterance import clean_transcript, heard_speech, is_stop
from ..audio.vad import EnergyVAD
from ..decide.local import imperative
from ..providers import claude_code
from ..providers.base import Message, ProviderError
from ..types import Frame, ToolSpec
from .base import LiveEvent, Usage

VENDOR = "claude-code"
RATE = 24_000
MAX_STEPS = 8  # model steps for one thing the user said
MAX_CALLS = 4  # tool calls taken from one step
HISTORY = 24  # messages kept for the next step
FRESH_FRAME_S = 0.8  # wait this long for a frame taken after an action
NO_SPEECH_MODEL = (
    "Live with Claude Code needs a speech model on this computer. Download one in Settings > Voice "
    "(or run: freefall speech-model install parakeet:v3), then leave it unselected there and turn Live on."
)

PROTOCOL = """

How this session works (it differs from a realtime voice session):
- You get the user's words as text, transcribed on their computer from an open microphone. Some of it can be background talk or noise that was not meant for you. If the newest words are not a request or a question for you, reply with exactly: SILENT
- You see the screen only when a screenshot is attached to the message. If you need to see it and none is attached, reply with exactly: LOOK
- You cannot call functions natively here. To use a tool, write one line per call, at the start of the line, with its arguments as JSON on the same line:
    TOOL act {"lines": ["click @\\"Search field\\"", "type \\"Jev\\"", "press enter"]}
    TOOL find {"target": "Apply button"}
    TOOL say {"text": "Done."}
    TOOL draw {"lines": ["circle @\\"Apply button\\" 30"]}
    TOOL task {"op": "delegate", "text": "what to do, in full"}
  After your TOOL lines, stop. The results come in the next message with a fresh screenshot: look at it to see what happened, and do not use check.
- In @"target", use the words visible on the element itself when it has any.
- Any other text you write is shown to the user on screen; it is not spoken. Keep it to a few words, in the user's language. While you are still working, write TOOL lines only.
- For a job of more than a few steps, or across several apps, use TOOL task with op delegate: the planner sees the screen itself and works while the user keeps talking."""

_TOOL = re.compile(r"^\s*TOOL\s+([a-z_]+)\s*(\{.*\})?\s*$")


def parse_reply(text: str, tools: Sequence[str]) -> tuple[list[tuple[str, dict]], str, str]:
    """(tool calls, text for the user, "" | "silent" | "look") from one step's
    reply. A TOOL line that cannot be read becomes text for nobody: it is
    dropped, and the model is told through the missing result."""
    calls: list[tuple[str, dict]] = []
    said: list[str] = []
    marker = ""
    for raw in text.splitlines():
        line = raw.strip()
        if not line:
            continue
        m = _TOOL.match(line)
        if m:
            name = m.group(1)
            try:
                args = json.loads(m.group(2) or "{}")
            except ValueError:
                args = None
            if name in tools and isinstance(args, dict) and len(calls) < MAX_CALLS:
                calls.append((name, args))
            continue
        bare = line.strip("`*. ").upper()
        if bare == "SILENT":
            marker = marker or "silent"
            continue
        if bare == "LOOK":
            marker = marker or "look"
            continue
        said.append(line)
    if calls:
        marker = ""
    return calls, "\n".join(said), marker


def speech_model(config) -> str | None:
    """The speech model on this computer to listen with: the configured one
    when it is one, else one that is downloaded. Never a hosted service."""
    stt = getattr(config, "stt", "") or ""
    if local_speech.is_local(stt) and local_speech.installed(stt):
        return stt
    return local_speech.downloaded()


class ClaudeCodeLiveBackend:
    max_fps = 2.0  # frames are only kept here, so a fresh one costs nothing
    burst_fps = 4.0
    audio_rate = RATE
    prefers_crops = False
    full_duplex = True  # LiveAgent does barge-in and the spoken stop

    def __init__(self, model: str, config=None, *, silence_ms: int = 500, provider=None, stt=None):
        self.model = model or claude_code.DEFAULT_MODEL
        self.name = f"{VENDOR}:{self.model}"
        self.config = config
        self.own_provider = provider is None  # False in tests, which pass a scripted one
        self.provider = provider or claude_code.ClaudeCodeProvider(self.model, config)
        self.stt = stt
        self.stt_spec = ""
        # Below 500 ms of silence the detector cuts words after a short pause (audio/vad.py).
        self.vad = EnergyVAD(rate=RATE, start_ms=150, hangover_ms=max(500, int(silence_ms)))
        self.q: asyncio.Queue[LiveEvent] = asyncio.Queue()
        self.system = ""
        self.tools: list[str] = []
        self.history: list[Message] = []
        self.frame: Frame | None = None
        self.frame_at = 0.0  # time.monotonic() when it arrived
        self.frames_to_model = 0
        self.steps = 0
        self.turn: asyncio.Task | None = None
        self.jobs: set[asyncio.Task] = set()
        self.pending: dict[str, str] = {}  # call id -> tool name, for the step that waits on them
        self.stale: set[str] = set()  # calls the user talked over: their answers are noted, nothing waits for them
        self.step_no = 0  # steps taken for what the user said last
        self.acted_at = 0.0
        self.calls = 0
        self.dropped = False  # speech started while work was under way
        self.hearing = asyncio.Lock()  # utterances are handled in the order they were said
        self.closed = False

    # ------------------------------------------------------------- lifecycle
    async def connect(self, system: str, tools: Sequence[ToolSpec]) -> None:
        if self.own_provider and not claude_code.find_claude(self.config):
            raise ProviderError(claude_code.INSTALL_HINT)
        if self.stt is None:
            spec = speech_model(self.config)
            if spec is None or local_speech.problem(spec):
                raise ProviderError(NO_SPEECH_MODEL)
            self.stt_spec = spec
            self.stt = make_stt(spec, self.config)
            local_speech.preload(spec)  # loaded while the user starts talking
        self.tools = [t.name for t in tools if t.name != "check"]
        self.system = system + PROTOCOL

    async def close(self) -> None:
        self.closed = True
        for t in [self.turn, *self.jobs]:
            if t is not None and not t.done():
                t.cancel()
        await self.q.put(LiveEvent("closed"))

    async def events(self) -> AsyncIterator[LiveEvent]:
        while True:
            ev = await self.q.get()
            yield ev
            if ev.kind == "closed":
                return

    # ----------------------------------------------------------------- input
    async def send_frame(self, frame: Frame, note: str = "") -> bool:
        """Kept, not sent: the newest frame goes out only with a model step."""
        self.frame, self.frame_at = frame, time.monotonic()
        return True

    async def send_audio(self, pcm: bytes, rate: int) -> None:
        if self.closed:
            return
        for ev in self.vad.feed(pcm, emit_speech=False):
            if ev.kind == "start":
                # The user talks: what the model is writing is for a request
                # that may just have changed. LiveAgent stops the running tools.
                self.dropped = self._drop_turn() or bool(self.pending)
                await self.q.put(LiveEvent("activity", active=True))
            elif ev.kind == "end":
                await self.q.put(LiveEvent("activity", active=False))
                self._spawn(self._heard(ev.pcm))

    async def send_text(self, text: str) -> None:
        """A note from Freefall (a delegated task ended): the model may tell the user."""
        self._remember("user", text)
        if self.turn is None and not self.pending:
            self._start_turn(frame=False, first=True)

    async def send_tool_result(self, call_id: str, name: str, result: dict) -> None:
        if call_id in self.stale:
            # Answered after the user had moved on: the model still learns what happened to it.
            self.stale.discard(call_id)
            self._remember("user", f"[result of {name}] {json.dumps(result, ensure_ascii=False)[:1200]}")
            return
        if call_id not in self.pending:
            return
        self.pending.pop(call_id)
        if name == "act":
            self.acted_at = time.monotonic()
        self._remember("user", f"[result of {name}] {json.dumps(result, ensure_ascii=False)[:1200]}")
        if not self.pending and self.turn is None and not self.dropped and not self.closed:
            self._start_turn(frame=True, first=False)

    # ------------------------------------------------------------------ turns
    def _spawn(self, coro) -> None:
        t = asyncio.get_running_loop().create_task(coro)
        self.jobs.add(t)
        t.add_done_callback(self.jobs.discard)

    def _remember(self, role: str, text: str) -> None:
        self.history.append(Message(role, text))
        del self.history[:-HISTORY]

    def _set_aside(self) -> None:
        """The user moved on: the calls still running are no longer waited for."""
        self.stale |= set(self.pending)
        self.pending.clear()
        while len(self.stale) > 32:
            self.stale.pop()

    def _drop_turn(self) -> bool:
        t, self.turn = self.turn, None
        if t is not None and not t.done():
            t.cancel()
            return True
        return False

    def _start_turn(self, *, frame: bool, first: bool) -> None:
        self._drop_turn()
        if first:
            self.step_no = 0
        self.turn = asyncio.get_running_loop().create_task(self._turn(frame))

    async def _heard(self, pcm: bytes) -> None:
        """One utterance ended: words on this computer, then a model step."""
        async with self.hearing:
            await self._heard_one(pcm)

    async def _heard_one(self, pcm: bytes) -> None:
        interrupted, self.dropped = self.dropped, False
        text = ""
        if heard_speech(pcm, RATE):
            try:
                text = clean_transcript(await self.stt.transcribe(pcm, RATE))
            except asyncio.CancelledError:
                raise
            except Exception as exc:
                await self.q.put(LiveEvent("error", text=f"speech model: {type(exc).__name__}: {exc}"[:200]))
        if not text:
            # A cough or a door: if it stopped work under way, the model
            # decides whether to pick it up again. Otherwise nothing happens.
            if interrupted and not self.closed:
                self._remember("user", "[Freefall note] A noise interrupted you; no words were heard.")
                self._start_turn(frame=True, first=True)
            return
        await self.q.put(LiveEvent("transcript_in", text=text, final=True))
        if is_stop(text):
            # LiveAgent stops everything on this transcript; no model step.
            self._drop_turn()
            self._set_aside()
            self._remember("user", f"[the user said] {text}")
            self._remember("assistant", "SILENT")
            return
        self._remember("user", f"[the user said] {text}")
        if interrupted:
            self._remember(
                "user",
                "[Freefall note] Those words interrupted what you were doing. If they were not for you, "
                "carry on with it; if they change the request, follow them.",
            )
        self._set_aside()
        self._start_turn(frame=imperative(text) or interrupted, first=True)

    async def _fresh_frame(self) -> Frame | None:
        """The newest frame, waiting a moment for one taken after the last action."""
        deadline = time.monotonic() + FRESH_FRAME_S
        while self.acted_at and self.frame_at < self.acted_at + 0.15 and time.monotonic() < deadline:
            await asyncio.sleep(0.05)
        return self.frame

    async def _turn(self, with_frame: bool) -> None:
        me = asyncio.current_task()
        try:
            looked = with_frame
            while not self.closed:
                self.step_no += 1
                if self.step_no > MAX_STEPS:
                    await self.q.put(LiveEvent("transcript_out", text=f"Stopped after {MAX_STEPS} steps."))
                    await self.q.put(LiveEvent("turn_complete"))
                    return
                frame = await self._fresh_frame() if looked else None
                note = (
                    "[A screenshot of the screen as it is now is attached.]"
                    if frame is not None
                    else "[No screenshot is attached. Reply LOOK if you need to see the screen.]"
                )
                messages = [Message("system", self.system), *self.history, Message("user", note)]
                text = ""
                async for chunk in self.provider.stream(messages, images=[frame] if frame is not None else ()):
                    text += chunk
                self.steps += 1
                if frame is not None:
                    self.frames_to_model += 1
                timing = getattr(self.provider, "timing", None)
                await self.q.put(
                    LiveEvent(
                        "usage",
                        usage=Usage(
                            in_text=getattr(timing, "input_tokens", 0) or 0,
                            out_text=getattr(timing, "output_tokens", 0) or 0,
                        ),
                    )
                )
                calls, said, marker = parse_reply(text, self.tools)
                if marker == "look" and not looked:
                    looked = True
                    continue  # the same step again, this time with the screen
                self._remember("assistant", text.strip() or "SILENT")
                if said and marker != "silent":
                    await self.q.put(LiveEvent("transcript_out", text=said[:400]))
                if not calls:
                    await self.q.put(LiveEvent("turn_complete"))
                    return
                for name, args in calls:
                    self.calls += 1
                    cid = f"cc_{self.calls}"
                    self.pending[cid] = name
                    await self.q.put(LiveEvent("tool_call", call_id=cid, name=name, args=args))
                return  # the next step starts when the results are in (send_tool_result)
        except asyncio.CancelledError:
            raise
        except Exception as exc:
            reason = " ".join(f"{exc}".split())[:240] or type(exc).__name__
            await self.q.put(LiveEvent("error", text=reason))
            await self.q.put(LiveEvent("transcript_out", text=reason))
            await self.q.put(LiveEvent("turn_complete"))
        finally:
            if self.turn is me:
                self.turn = None


def create(model: str, config, silence_ms: int = 500, **kw) -> ClaudeCodeLiveBackend:
    return ClaudeCodeLiveBackend(model, config, silence_ms=silence_ms, **kw)
