"""Live on a Claude plan: speech is recognized on this computer, and the model
is the user's own Claude Code CLI (providers/claude_code.py). Local change,
not upstream.

    mic PCM ─> EnergyVAD ─> speech model on this computer (Parakeet...) ─> words
    newest screen frame (kept here, sent only with a model step)
    words + frame ─> one `claude -p` kept for the session (no tools) ─> TOOL lines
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

Speed. A step is one reply of the model, and three things keep them few and
short. The CLI process is kept between steps (`ClaudeCodeSession`), and a new
one is started ahead whenever one is dropped, so a step does not wait for the
CLI to start. The model points in the pixels of the screenshot it was sent
(`points_in_pixels`; LiveAgent lets such a backend write coordinates), so a
click needs no second model call to find its target. And a request that its
tool calls finish ends there (DONE): no step is spent on looking at the result
unless a call failed.
"""

from __future__ import annotations

import asyncio
import json
import re
import sys
import time
from dataclasses import dataclass, field
from io import BytesIO
from typing import AsyncIterator, Sequence

import numpy as np
from PIL import Image, ImageChops

from ..audio import local_speech
from ..audio.stt import make_stt
from ..audio.utterance import clean_transcript, heard_speech, is_stop
from ..audio.vad import EnergyVAD
from ..commands import quote
from ..decide.local import imperative
from ..draw import MAX_ANSWER
from ..providers import claude_code
from ..providers.base import Message, ProviderError
from ..types import Frame, ToolSpec
from .base import LiveEvent, Usage

VENDOR = "claude-code"
RATE = 24_000
MAX_STEPS = 8  # model steps for one thing the user said
MAX_CALLS = 4  # tool calls taken from one step
HISTORY = 24  # messages kept, to tell a new CLI process what happened so far
MAX_SESSION_TURNS = 24  # steps in one CLI process: each keeps its screenshot in Claude Code's context
REACT_S = 0.45  # after an action, wait at most this long for the screen to react
REACT_FROM_S = 0.1  # frames taken sooner than this after it still show the screen before it
# A reply longer than this, or of several lines, goes on the answer card (it
# grows, scrolls and stays until dismissed) instead of the bubble, which shows
# four short lines for a few seconds.
LONG_REPLY = 90
NO_SPEECH_MODEL = (
    "Live with Claude Code needs a speech model on this computer. Download one in Settings > Voice "
    "(or run: freefall speech-model install parakeet:v3), then leave it unselected there and turn Live on."
)

_MOD = "ctrl" if sys.platform == "win32" else "cmd"
PROMPT = f"""You are Freefall, a voice and screen assistant on the user's {"Windows PC" if sys.platform == "win32" else "Mac"}. The user speaks through an open microphone; their words are transcribed on their computer and reach you as text. You act on their computer by writing tool lines.

What you receive:
- "[the user said] ..." lines. The microphone is open, so some of it can be background talk or noise that was not meant for you. If the newest words are not a request or a question for you, reply with exactly: SILENT
- A screenshot only when one is attached to the message; its size in pixels is given. If you need to see the screen and none is attached, reply with exactly: LOOK
- "[result of TOOL] ..." lines with what your tool calls did, and "[Freefall note] ..." lines.

Tools. One line per call, at the start of the line, with its arguments as JSON on the same line:
    TOOL act {{"lines": ["click 640 212", "type \\"Jev\\"", "press enter"]}}
    TOOL find {{"target": "Apply button"}}
    TOOL say {{"text": "..."}}
    TOOL draw {{"lines": ["circle 640 212 30"]}}
    TOOL task {{"op": "delegate", "text": "what to do, in full"}}
- act runs Freefall command lines in order, at most 12 per call:
    click X Y    double X Y    move X Y    scroll X Y 0 5    drag X1 Y1 X2 Y2
    type "text"  press enter   press {_MOD}+a    wait 300
  X Y are pixels of the attached screenshot: point at the middle of what you see there. Without a screenshot, or for something you cannot see in it, write @"target" in place of X Y, with the words visible on the element ("Search field", "second result"), and Freefall locates it.
  To fill a field: click it, then type "text", then press enter if it should submit.
- find checks whether an element exists; its ref (t1) works as @t1.
- say shows a short message. draw shows where on the screen, never acting: circle X Y 30, arrow X1 Y1 X2 Y2, label X Y "text", step 1 X Y "text", clear.
- task: op "delegate" hands a job of more than a few steps, or across several apps, to the planner, which sees the screen itself and works while the user keeps talking; also "add", "status", "stop".

After your TOOL lines, stop. Their results come in the next message with a fresh screenshot: look at it to see what happened.
If the calls you just wrote finish the request and nothing depends on seeing their result, end your reply with a line that starts with DONE, with a few words for the user after it if they help (DONE Hecho.). Then no further message comes unless a call fails. Never use DONE when a later step depends on what the screen shows afterwards.

Any other text you write is shown to the user on screen; it is not spoken. Answer in the user's language, in a few words; write more only when the user asked a question that needs it. While you are still working, write TOOL lines only.
If a tool fails, fix it or tell the user in a few words. If the user corrects you, follow the correction. Spelled letters ("J E V") mean that exact word."""

_TOOL = re.compile(r"^\s*TOOL\s+([a-z_]+)\s*(\{.*\})?\s*$")
_DONE = re.compile(r"^\s*DONE\b[\s:.,-]*(.*)$")
# An act line that points with numbers right after its verb (click 640 212).
_RAW_POINT = re.compile(r"^\s*[A-Za-z_]+\s+-?\d+\s+-?\d+\b")


@dataclass
class Reply:
    """One step's reply, read. `marker`: "" | "silent" | "look"."""

    calls: list[tuple[str, dict]] = field(default_factory=list)
    said: str = ""
    marker: str = ""
    done: bool = False  # the calls finish the request: no step to look at their result
    closing: str = ""  # words for the user once they have run

    @property
    def points(self) -> bool:
        """Some act line points in pixels, which only a screenshot can give."""
        return any(
            name == "act" and any(isinstance(line, str) and _RAW_POINT.match(line) for line in _lines(args))
            for name, args in self.calls
        )


_POINT = re.compile(r"^\s*([A-Za-z_]+)\s+(-?\d+)\s+(-?\d+)(?:\s+(-?\d+)\s+(-?\d+))?")


def act_points(calls: list[tuple[str, dict]]) -> list[tuple[int, int]]:
    """The pixels act lines point at (both ends of a drag)."""
    out = []
    for name, args in calls:
        if name != "act":
            continue
        for line in _lines(args):
            m = _POINT.match(line) if isinstance(line, str) else None
            if m:
                out.append((int(m[2]), int(m[3])))
                if m[1].lower() == "drag" and m[4] is not None:
                    out.append((int(m[4]), int(m[5])))
    return out


def _lines(args: dict) -> list:
    lines = args.get("lines")
    if isinstance(lines, str):
        return lines.splitlines()
    return lines if isinstance(lines, list) else []


def parse_reply(text: str, tools: Sequence[str]) -> Reply:
    """A TOOL line that cannot be read (bad JSON, a tool it was not given, one
    past the limit) is dropped: it never runs and is never shown."""
    r = Reply()
    said: list[str] = []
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
            if name in tools and isinstance(args, dict) and len(r.calls) < MAX_CALLS:
                r.calls.append((name, args))
            continue
        bare = line.strip("`*. ").upper()
        if bare == "SILENT":
            r.marker = r.marker or "silent"
            continue
        if bare == "LOOK":
            r.marker = r.marker or "look"
            continue
        if d := _DONE.match(line.strip("`* ")):
            r.done = True
            r.closing = d.group(1).strip()
            continue
        said.append(line)
    r.said = "\n".join(said)
    if r.calls:
        r.marker = ""
    else:
        # Nothing to run: DONE only closes the reply, its words are the reply.
        r.said = "\n".join(s for s in (r.said, r.closing) if s)
        r.done, r.closing = False, ""
    return r


def speech_model(config) -> str | None:
    """The speech model on this computer to listen with: `local_stt` when it
    is downloaded, else the configured `stt` when it is one, else one that is
    downloaded. Never a hosted service."""
    prefer = getattr(config, "local_stt", "") or ""
    if local_speech.is_local(prefer) and local_speech.installed(prefer):
        return prefer
    stt = getattr(config, "stt", "") or ""
    if local_speech.is_local(stt) and local_speech.installed(stt):
        return stt
    return local_speech.downloaded()


def fold(history: Sequence[Message]) -> str:
    """What happened so far, as text for a CLI process that has not seen it."""
    if len(history) <= 1:
        return history[0].content if history else ""
    return "Earlier in this conversation:\n\n" + "\n\n".join(f"[{m.role}]\n{m.content}" for m in history)


class ClaudeCodeLiveBackend:
    max_fps = 2.0  # frames are only kept here, so a fresh one costs nothing
    burst_fps = 4.0
    audio_rate = RATE
    prefers_crops = False
    full_duplex = True  # LiveAgent does barge-in and the spoken stop
    points_in_pixels = True  # LiveAgent lets this backend write coordinates in act lines

    def __init__(self, model: str, config=None, *, silence_ms: int = 500, provider=None, stt=None, session=None):
        """`provider` (tests): a scripted model, one stateless step at a time.
        `session` (tests): a factory `(model, system, config)` for the kept
        CLI process. With neither, the real CLI process is kept."""
        self.model = model or claude_code.DEFAULT_MODEL
        self.name = f"{VENDOR}:{self.model}"
        self.config = config
        self.provider = provider
        self.session_factory = None if provider is not None else (session or claude_code.ClaudeCodeSession)
        self.real_cli = provider is None and session is None
        self.session = None
        self.warming: asyncio.Task | None = None
        self.sessions_started = 0
        self.stt = stt
        self.stt_spec = ""
        # Below 500 ms of silence the detector cuts words after a short pause (audio/vad.py).
        self.vad = EnergyVAD(rate=RATE, start_ms=150, hangover_ms=max(500, int(silence_ms)))
        self.q: asyncio.Queue[LiveEvent] = asyncio.Queue()
        self.system = PROMPT
        self.tools: list[str] = []
        self.history: list[Message] = []
        self.unsent: list[Message] = []  # what the kept CLI process has not been told yet
        self.frame: Frame | None = None  # the last one LiveAgent forwarded
        self.screen = None  # the session (attach): its ring has every frame the moment it arrives
        self.frames_to_model = 0
        self.steps = 0
        self.turn: asyncio.Task | None = None
        self.jobs: set[asyncio.Task] = set()
        self.pending: dict[str, str] = {}  # call id -> tool name, for the step that waits on them
        self.stale: set[str] = set()  # calls the user talked over: their answers are noted, nothing waits for them
        self.cards: dict[str, str] = {}  # call id -> a long reply on its way to the answer card
        self.closing: str | None = None  # not None: the pending calls finish the request (DONE)
        self.all_ok = True
        self.step_no = 0  # steps taken for what the user said last
        self.acted_t = 0.0  # the session clock when this request's last action finished
        self.batch_acted = False  # the calls now running include an action
        self.calls = 0
        self.dropped = False  # speech started while work was under way
        self.hearing = asyncio.Lock()  # utterances are handled in the order they were said
        self.closed = False
        self.warm_s: float | None = None  # how long warming the speech model took

    # ------------------------------------------------------------- lifecycle
    async def connect(self, system: str, tools: Sequence[ToolSpec]) -> None:
        """`system` is LiveAgent's prompt for a realtime voice model; this
        backend works differently enough (text in, tool lines out, pixels)
        to bring its own, so only the tool names are taken from the caller."""
        if self.real_cli and not claude_code.find_claude(self.config):
            raise ProviderError(claude_code.INSTALL_HINT)
        if self.stt is None:
            spec = speech_model(self.config)
            if spec is None or local_speech.problem(spec):
                raise ProviderError(NO_SPEECH_MODEL)
            self.stt_spec = spec
            self.stt = make_stt(spec, self.config)
            # Load the model and run it once on quiet sound now, while Live
            # starts: the first inference of an ONNX graph is several times
            # slower than the next ones, and the first thing the user says
            # should not pay for it. The text is thrown away.
            self.warmup = asyncio.get_running_loop().create_task(self._warm())
        self.tools = [t.name for t in tools if t.name != "check"]
        self._new_session()  # started now, so the first step does not wait for the CLI

    async def _warm(self) -> None:
        quiet = (np.random.default_rng(0).normal(0, 30, RATE).astype(np.int16)).tobytes()
        t0 = time.monotonic()
        try:
            await self.stt.transcribe(quiet, RATE)
            self.warm_s = time.monotonic() - t0
        except Exception:
            pass  # a real utterance reports any problem

    async def close(self) -> None:
        self.closed = True
        for t in [self.turn, self.warming, getattr(self, "warmup", None), *self.jobs]:
            if t is not None and not t.done():
                t.cancel()
        if self.session is not None:
            await self.session.close()
        await self.q.put(LiveEvent("closed"))

    async def events(self) -> AsyncIterator[LiveEvent]:
        while True:
            ev = await self.q.get()
            yield ev
            if ev.kind == "closed":
                return

    # ------------------------------------------------------ the kept CLI process
    def _new_session(self) -> None:
        """Start a CLI process ahead of the step that will use it. Nothing is
        sent to the model by starting it."""
        if self.session_factory is None or self.closed:
            return
        s = self.session_factory(self.model, self.system, self.config)
        self.session, self.sessions_started = s, self.sessions_started + 1
        self.warming = asyncio.get_running_loop().create_task(s.start())

    async def _session(self):
        """A started process that can take a turn; a new one when the last was
        dropped, failed, or has taken its share of turns."""
        for attempt in (1, 2):
            s, warming = self.session, self.warming
            if warming is not None:
                try:
                    await warming  # raises what start() raised: no CLI, not allowed to run
                except asyncio.CancelledError:
                    if asyncio.current_task().cancelling():
                        raise
                finally:
                    if self.warming is warming:
                        self.warming = None
            if s is not None and s.usable and s.turns < MAX_SESSION_TURNS:
                return s
            if s is not None:
                await s.close()
            if attempt == 1:
                self._new_session()
        raise ProviderError("Claude Code did not start")

    async def _ask(self, note: str, frame: Frame | None) -> str:
        """One model step: what the model has not seen yet, the note about the
        screen, and the frame when there is one. Returns the whole reply."""
        text = ""
        if self.provider is not None:
            messages = [Message("system", self.system), *self.history, Message("user", note)]
            async for chunk in self.provider.stream(messages, images=[frame] if frame is not None else ()):
                text += chunk
            timing = getattr(self.provider, "timing", None)
        else:
            s = await self._session()
            # A new process is told what happened so far; a kept one only what is new.
            body = fold(self.history) if s.turns == 0 else "\n\n".join(m.content for m in self.unsent)
            blocks = [claude_code.image_block(frame)] if frame is not None else []
            blocks.append({"type": "text", "text": f"{body}\n\n{note}".strip()})
            async for chunk in s.ask(blocks):
                text += chunk
            timing = s.timing
        self.unsent.clear()
        self.steps += 1
        if frame is not None:
            self.frames_to_model += 1
        await self.q.put(
            LiveEvent(
                "usage",
                usage=Usage(
                    in_text=getattr(timing, "input_tokens", 0) or 0, out_text=getattr(timing, "output_tokens", 0) or 0
                ),
            )
        )
        return text

    # ----------------------------------------------------------------- input
    def attach(self, session) -> None:
        """LiveAgent hands the session over. A step reads the newest frame
        from its ring: LiveAgent forwards frames at its own pace (at most two
        a second, only changed ones), so waiting for a forwarded one cost up
        to 0.8 s in every order after an action that changed nothing."""
        self.screen = session

    async def send_frame(self, frame: Frame, note: str = "") -> bool:
        """Kept, not sent: a frame goes out only with a model step."""
        self.frame = frame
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
        if call_id in self.cards:
            # The answer card for a long reply. Not drawn (a client that does
            # not draw, a limit): the bubble shows what fits.
            text = self.cards.pop(call_id)
            if not result.get("ok"):
                await self.q.put(LiveEvent("transcript_out", text=text[:400]))
            await self.q.put(LiveEvent("turn_complete"))
            return
        noted = f"[result of {name}] {json.dumps(result, ensure_ascii=False)[:1200]}"
        if call_id in self.stale:
            # Answered after the user had moved on: the model still learns what happened to it.
            self.stale.discard(call_id)
            self._remember("user", noted)
            return
        if call_id not in self.pending:
            return
        self.pending.pop(call_id)
        if name == "act":
            self.batch_acted = True
            if self.screen is not None:
                self.acted_t = self.screen.clock.now()
        if not result.get("ok", True):
            self.all_ok = False
        self._remember("user", noted)
        if self.pending or self.turn is not None or self.dropped or self.closed:
            return
        closing, self.closing = self.closing, None
        if closing is not None and self.all_ok:
            await self._show(closing)  # the request ends here: no step to look at the result
        else:
            self._start_turn(frame=True, first=False, after_act=self.batch_acted)

    # ------------------------------------------------------------------ turns
    def _spawn(self, coro) -> None:
        t = asyncio.get_running_loop().create_task(coro)
        self.jobs.add(t)
        t.add_done_callback(self.jobs.discard)

    def _remember(self, role: str, text: str) -> None:
        m = Message(role, text)
        self.history.append(m)
        del self.history[:-HISTORY]
        if role == "user":
            self.unsent.append(m)

    def _set_aside(self) -> None:
        """The user moved on: the calls still running are no longer waited for."""
        self.stale |= set(self.pending)
        self.pending.clear()
        self.closing = None
        while len(self.stale) > 32:
            self.stale.pop()

    def _drop_turn(self) -> bool:
        t, self.turn = self.turn, None
        if t is not None and not t.done():
            t.cancel()
            # The process that was answering takes no other turn: one starts
            # now, ready by the time the user has finished talking.
            self._new_session()
            return True
        return False

    def _start_turn(self, *, frame: bool, first: bool, after_act: bool = False) -> None:
        self._drop_turn()
        if first:
            self.step_no = 0
        self.turn = asyncio.get_running_loop().create_task(self._turn(frame, after_act))

    async def _show(self, text: str) -> None:
        """Words for the user, then the end of the turn: on the bubble when
        they fit there, else on the answer card."""
        text = text.strip()
        if len(text) > LONG_REPLY or "\n" in text:
            self.calls += 1
            cid = f"cc_card_{self.calls}"
            self.cards[cid] = text
            line = "answer " + quote("".join(c for c in text[:MAX_ANSWER] if c.isprintable() or c in "\n\t"))
            await self.q.put(LiveEvent("tool_call", call_id=cid, name="draw", args={"lines": [line]}))
            return  # turn_complete follows the card's result (send_tool_result)
        if text:
            await self.q.put(LiveEvent("transcript_out", text=text))
        await self.q.put(LiveEvent("turn_complete"))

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
                self._set_aside()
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

    def _newest(self) -> Frame | None:
        """The newest frame the app sent, never one from while it holds frames
        (something private on screen: Session.frame_hold)."""
        if self.screen is None:  # used without a session: what was forwarded
            return self.frame
        f = self.screen.ring.newest()
        hold = getattr(self.screen, "frame_hold", None)
        return f if f is not None and (hold is None or hold(f) is None) else None

    async def _fresh_frame(self, after_act: bool) -> Frame | None:
        """The frame for a step. Only a step that looks at the result of this
        request's own action waits, and only until the screen reacts to it."""
        if after_act and self.screen is not None and self.acted_t:
            t = self.acted_t + REACT_FROM_S
            await self.screen.ring.wait_for(lambda f: f.changed and f.t > t, timeout=REACT_S)
        return self._newest()

    def _moved(self, sent: Frame, calls: list[tuple[str, dict]]) -> bool:
        """What the model pointed at changed on screen while it answered (or
        nearly all of the screen did). A clock or a blinking cursor elsewhere
        does not count: asking again costs a whole step."""
        now = self._newest()
        if now is None or now is sent or now.jpeg == sent.jpeg:
            return False
        try:
            with Image.open(BytesIO(sent.jpeg)) as im:
                a = im.convert("L")
            with Image.open(BytesIO(now.jpeg)) as im:
                b = im.convert("L")
        except Exception:
            return True  # cannot compare: look again
        if a.size != b.size:
            return True
        d = ImageChops.difference(a, b).point(lambda v: 255 if v > 24 else 0)
        if d.histogram()[255] > 0.35 * a.width * a.height:
            return True
        for x, y in act_points(calls):
            spot = d.crop((max(0, x - 30), max(0, y - 30), min(a.width, x + 30), min(a.height, y + 30)))
            if spot.width and spot.height and spot.histogram()[255] > 0.05 * spot.width * spot.height:
                return True
        return False

    async def _turn(self, with_frame: bool, after_act: bool = False) -> None:
        me = asyncio.current_task()
        try:
            looked, again = with_frame, False
            while not self.closed:
                self.step_no += 1
                if self.step_no > MAX_STEPS:
                    await self._show(f"Stopped after {MAX_STEPS} steps.")
                    return
                frame = await self._fresh_frame(after_act) if looked else None
                after_act = False
                note = (
                    f"[A screenshot of the screen as it is now is attached; it is {frame.width}x{frame.height} pixels.]"
                    if frame is not None
                    else "[No screenshot is attached. Reply LOOK if you need to see the screen.]"
                )
                text = await self._ask(note, frame)
                r = parse_reply(text, self.tools)
                if not looked and (r.marker == "look" or r.points):
                    # It asked to look, or pointed in pixels without a
                    # screenshot to point in: the same step, with the screen.
                    looked = True
                    continue
                if r.points and not again and frame is not None and self._moved(frame, r.calls):
                    # The screen changed while it answered: the pixels it
                    # pointed at may hold something else now. Once more, on
                    # the screen as it is.
                    again = True
                    self._remember("user", "[Freefall note] The screen changed while you were answering. Here it is now.")
                    continue
                self._remember("assistant", text.strip() or "SILENT")
                if not r.calls:
                    await self._show(r.said if r.marker != "silent" else "")
                    return
                if r.said:
                    await self.q.put(LiveEvent("transcript_out", text=r.said[:400]))
                self.closing, self.all_ok, self.batch_acted = (r.closing if r.done else None), True, False
                for name, args in r.calls:
                    self.calls += 1
                    cid = f"cc_{self.calls}"
                    self.pending[cid] = name
                    await self.q.put(LiveEvent("tool_call", call_id=cid, name=name, args=args))
                return  # what comes next is decided when the results are in (send_tool_result)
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
