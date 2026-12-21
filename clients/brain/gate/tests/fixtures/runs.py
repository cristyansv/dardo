"""Write tests/fixtures/runs.json: what the Python gate says about whole lines.

`gate_cases.json` holds the rules alone. Here each case is one call of the
server's gate: `assess` (rules, fast path, risk score, floor) or `finalize`
(checked again in order, the user asked, the keys and the typed line kept),
with everything it depends on. The cases are every call the Python tests of the
gate make, and random mixes of the parts below.

Run it with the repo's environment, after any change to the Python gate:

    PYTHONPATH=src .venv/bin/python -B clients/brain/gate/tests/fixtures/runs.py
"""

import asyncio
import copy
import json
import math
import random
import re
import sys
import types
from pathlib import Path

import pytest

import freefall.act.keys as keys
from freefall.commands import Command, parse_line
from freefall.decide.base import Answer, MalformedDecision
from freefall.elements import ElementTable
from freefall.safety.gate import SafetyGate, TypedLine, Verdict
from freefall.server.dispatch import WireGate

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[4]
FIXTURE = HERE / "runs.json"
TESTS = [
    "test_gate_*.py",
    "test_safety_*.py",
    "test_hold_bypass_probes.py",
    "test_refused_retry_asks_again.py",
    "test_risk_word_forms.py",
    "test_nemotron_decider.py",
]
SETTINGS = dict(platform="macos", live=True, confirmations=True, off=False, fast_path=True, threshold=0.6)
STATE = dict(held=[], reported=[], typed="", overflow=False)
LANDING = dict(targets=[], planned=[], app=None, context="", fast=True, says=0.0, text_only=False)
VERDICT = dict(action="allow", reason="", risk=None, backend="", quick=False)
HOSTS = {"macos": "darwin", "windows": "win32", "linux": "linux"}


# ---------------------------------------------------------------- the calls of the Python tests


class Heard:
    """A decider whose answer is written down."""

    def __init__(self, inner):
        self.inner = inner
        self.says = 0.0

    def __getattr__(self, name):
        return getattr(self.inner, name)

    async def decide(self, questions, **about):
        try:
            answers = await self.inner.decide(questions, **about)
        except MalformedDecision:
            self.says = "malformed"
            raise
        except asyncio.CancelledError:
            self.says = "timeout"
            raise
        except Exception:
            self.says = "unreachable"
            raise
        found = [a for a in answers or () if getattr(a, "name", None) == "risk"]
        if not found:
            self.says = "nothing"
        elif isinstance(found[0].score, (int, float)) and not isinstance(found[0].score, bool):
            self.says = float(found[0].score)
        else:
            self.says = "other"
        return answers


class Recorder:
    """A pytest plugin: every call of the gate, as a case."""

    def __init__(self):
        self.cases = []

    def note(self, gate, cmd, **more):
        settings = dict(
            platform=gate.platform,
            live=gate.live,
            confirmations=bool(gate.confirmations),
            off=gate.mode == "off",
            fast_path=bool(gate.fast_path),
            threshold=float(gate.threshold),
        )
        reported = gate.s.state.get("held") or [] if isinstance(gate, WireGate) else []
        if not isinstance(reported, list) or not all(isinstance(k, str) for k in reported):
            reported = None
        state = dict(held=sorted(gate.held), reported=reported, typed=gate.typed_line, overflow=gate.typed_overflow)
        case = settings | state | dict(verb=cmd.verb, args=cmd.args, raw=cmd.raw) | more
        try:
            self.cases.append(json.loads(json.dumps(case)))
        except (TypeError, ValueError):
            pass  # an argument JSON cannot hold never comes from the parser

    def pytest_sessionstart(self):
        assess, finalize, wire_finalize = SafetyGate.assess, SafetyGate.finalize, WireGate.finalize
        recorder = self

        async def noted_assess(
            gate, cmd, frame=None, context="", under="", targets=(), held=(), allow_fast=True, app=None
        ):
            if under or (gate.live and gate.mode == "off"):  # the server never does either
                return await assess(gate, cmd, frame, context, under, targets, held, allow_fast, app)
            landing = dict(targets=list(targets), planned=sorted(held), app=app, context=context, fast=allow_fast)
            before = copy.copy(gate)
            before.held, before.line = set(gate.held), copy.copy(gate.line)
            heard = None
            if gate.decider is not None:
                gate = copy.copy(gate)
                gate.decider = heard = Heard(gate.decider)
            verdict = await assess(gate, cmd, frame, context, under, targets, held, allow_fast, app)
            says = heard.says if heard else None
            text_only = bool(heard and getattr(heard.inner, "text_only", False))
            recorder.note(before, cmd, says=says, text_only=text_only, **landing)
            return verdict

        def noted(original):
            async def run(gate, cmd, v):
                given = dict(action=v.action, reason=v.reason, risk=v.risk, backend=v.backend, quick=v.fast)
                recorder.note(gate, cmd, given=given)
                return await original(gate, cmd, v)

            return run

        SafetyGate.assess = noted_assess
        SafetyGate.finalize = noted(finalize)
        WireGate.finalize = noted(wire_finalize)
        self.undo = lambda: [
            setattr(SafetyGate, "assess", assess),
            setattr(SafetyGate, "finalize", finalize),
            setattr(WireGate, "finalize", wire_finalize),
        ]

    def pytest_sessionfinish(self):
        self.undo()


def recorded() -> list[dict]:
    sys.path.insert(0, str(ROOT / "tests"))
    files = [str(p) for pattern in TESTS for p in sorted((ROOT / "tests").glob(pattern))]
    # What only reads the rules, or measures them, makes no calls worth keeping.
    files = [f for f in files if not f.endswith(("_backtracking.py", "_never_laxer.py", "_parity_fixture.py"))]
    recorder = Recorder()
    code = pytest.main([*files, "-q", "-p", "no:cacheprovider", "--no-header", "-x"], plugins=[recorder])
    assert code == 0, "the Python tests fail"
    return recorder.cases


# ---------------------------------------------------------------- random mixes

ROLES = ["AXButton"] * 3 + ["AXTextField"] * 5 + ["AXTextArea"] * 4 + ["AXSearchField"] * 2
ROLES += ["AXComboBox", "field", "field", "combobox", "document", "document", "AXCheckBox", "button", "AXSecureTextField"]
NAMES = ["OK", "Cancel", "Don't Save", "Keep Editing", "Delete selected", "Send", "Save", "Close", "Move to Trash"]
NAMES += ["Search", "Notes", "Title", "City", "Message", "Reply to Bob", "Address and search bar", "Search or enter address"]
NAMES += ["Email address", "Password", "Digit 1", "x", "🗑", "Имя", "Поиск", "搜索", "이름", "Сard", "Ѕеnd", "Θέμα", "Straße"]
NAMES += ["Source Editor", "Editor content; main.py", "Editor for main.rs", "terminal_output", "Ask Copilot", "Ciudad"]
NAMES += ["Enviar", "SUBMİT", "Löschen", "Annuler", "取消", "Nombre", "Naïve title", "Zip\u200bzip", 'Say "hi"', "a" * 100]
IDS = ["send_button", "delete-button", "urlbar-input", "WEB_BROWSER_ADDRESS_AND_SEARCH_FIELD ", "f1", "main"]
DIALOGS = ["Delete Report 12? This cannot be undone.", "Save changes?", "Rename", "Send now? " + "z" * 220, 'Buy "Pro"?\nPay']
AROUND = ["Chat", "Terminal", "Message actions", "Toolbar", "debug_console", "Inbox", "Delete account"]
APPS = [None, "com.apple.Notes", "com.apple.TextEdit", "com.microsoft.VSCode", "com.apple.dt.Xcode", "com.apple.Safari"]
APPS += ["com.jetbrains.intellij", "com.apple.mail", "md.obsidian"]
ON_ELEMENT = ["press #1"] * 3 + ['type #1 "hello"'] * 2 + ['type #1 "hello world"', 'type #1 "a\\tb"', 'type #1 "a\\t b"']
ON_ELEMENT += ['type #1 "hi\\n"', 'type #1 "sudo ls"', 'type #1 "m"', "focus #1"]
LINES = ["click 10 10", "double 10 10", "drag 1 1 9 9", "move 5 5", "scroll 10 10 0 3", 'open "Notes"', 'say "hi"']
LINES += ["press return"] * 12 + ["press space"] * 3 + ["hold return"] * 3 + ["press shift+return"] * 3
LINES += ["hold space", "press cmd+return"]
LINES += ["press control+return", "press option+return", "press control+m", "press control+j", "press m", "press tab"]
LINES += ["press delete", "press cmd+delete", "press cmd+q", "press cmd+w", "press option+f4", "press a", "press cmd+l"]
LINES += ["press shift+forwarddelete", "press cmd+r", "press rightcmd+shift+d", "press escape", "wait 100"]
LINES += ["hold cmd", "hold control", "hold shift", "hold a", "hold left", "hold mouse", "release mouse", "release all"]
LINES += ["release cmd", "release control", "release shift", 'type "hello"', 'type "hello world"', 'type "x\\ty z"']
LINES += ['type "do ls"', 'type "sudo ls"', 'type "q"', 'type "m"', 'type "w "', 'type "run --live --yes-live"']
LINES += ['type "a\\nb"', 'type "serve"', 'type "delete it"', 'type "x\\\\"', 'type "ls\\n"', 'type "D"']
# What the line grammar has no escape for.
TEXTS = ["\u200bx", "a\u202eb", "\x19 ", "a\x1b b", "a\u2028b", "x\x0b", "a\x03", "j\\", "\r", "é\x85", "a\tb\u2029", "\x7f x"]
HELD = [[]] * 24 + [["cmd"], ["shift"], ["control"], ["mouse"], ["rightcmd"], ["cmd", "shift"], ["delete"], ["option"]]
HELD += [["rightcontrol"], ["return"], ["cmd", "mouse"], ["right"]]
REPORTED = [[]] * 24 + [["ctrl"], ["mouse_left"], ["win"], None, ["shift"], ["q"], [" RightAlt "], ["cmd", "mouse_left"]]
TYPED = [""] * 3 + ["su", "sudo", "freefall run ", "freefall ", "rm -rf ~", "echo hi", "x\\", "su\\", "cur", "format c: "]
TYPED += ["a" * 3999, "a" * 4000, "sudo ls;" + "a" * 3990, "ls | freefall connect --confirm ", "$'\\x73'"]
CONTEXTS = ["", "Task: send Bob the report", "Task: open my notes", "Task: save it\nMore words"]
SAYS = [0.0] * 40 + [1.0, 2.0, 2.4, 2.5, 3.0, 4.0, 0.5, 1.5, 3.5, 4.0001, -1.0, 7.0, math.inf, None, None]
SAYS += ["timeout", "unreachable", "malformed", "nothing", "other"]
REASONS = [("allow", ""), ("confirm", "risk 0.90 >= 0.6"), ("confirm", 'target is button "Delete selected"')]
REASONS += [("confirm", "the focused element is unknown"), ("deny", "repeated action"), ("confirm", "sends: cmd+return")]


def element(rng: random.Random) -> dict:
    el = dict(n=1, role=rng.choice(ROLES), x=0, y=0, w=20, h=20)
    if rng.random() < 0.85:
        el[rng.choice(["title", "title", "label", "placeholder", "help"])] = rng.choice(NAMES)
    if rng.random() < 0.15:
        el["help"] = rng.choice(NAMES)
    if rng.random() < 0.2:
        el["id"] = rng.choice(IDS)
    if rng.random() < 0.15:
        el["dialog"] = rng.choice(DIALOGS)
    for around in ("ancestor", "layer", "context"):
        if rng.random() < 0.08:
            el[around] = rng.choice(AROUND)
    if rng.random() < 0.05:
        el["subrole"] = rng.choice(["AXSecureTextField", "AXStandardWindow"])
    return el


INPUTS = ["AXTextField", "AXTextArea", "AXTextArea", "AXSearchField", "AXComboBox", "field", "combobox", "document"]
PLAIN = ["Notes", "Title", "City", "Ciudad", "Body", "Search or enter address", "Address and search bar", "Find"]
PLAIN += ["Source Editor", "Editor content; main.py", "Editor for main.rs", "terminal_output", "Ask Copilot", ""]


def text_input(rng: random.Random) -> dict:
    """Named nothing risky, most of the time: what Return does there decides."""
    el = dict(n=1, role=rng.choice(INPUTS), title=rng.choice(PLAIN), x=0, y=0, w=20, h=20)
    if rng.random() < 0.2:
        el["id"] = rng.choice(["urlbar-input", "WEB_BROWSER_ADDRESS_AND_SEARCH_FIELD ", "main"])
    for around in ("ancestor", "layer", "context"):
        if rng.random() < 0.1:
            el[around] = rng.choice(["Chat", "Terminal", "Toolbar", "debug_console", "Inbox"])
    return el


def line(rng: random.Random, el: dict) -> Command:
    text = rng.choice(ON_ELEMENT if rng.random() < 0.45 else LINES)
    table = ElementTable("t", 1, 100, 100, {1: el}, False)
    cmd = parse_line(text, width=100, height=100, elements=table)
    assert isinstance(cmd, Command), (text, cmd)
    if cmd.verb in ("type", "el_type") and rng.random() < 0.3:
        cmd.args["text"] = rng.choice(TEXTS)
    return cmd


def settings(rng: random.Random) -> dict:
    live = rng.random() < 0.8
    return dict(
        platform=rng.choice(["macos", "macos", "windows", "linux"]),
        live=live,
        confirmations=rng.random() < 0.85,
        off=not live and rng.random() < 0.3,
        fast_path=rng.random() < 0.9,
        threshold=rng.choice([0.6] * 9 + [0.5, 1.0, 0.0]),
        held=rng.choice(HELD),
        reported=rng.choice(REPORTED),
    )


def mixed(rng: random.Random, assess: bool) -> dict:
    el = text_input(rng) if rng.random() < 0.5 else element(rng)
    case = settings(rng)
    host(case["platform"])
    cmd = line(rng, el)
    case |= dict(verb=cmd.verb, args=cmd.args, raw=cmd.raw)
    if assess:
        landed = text_input if rng.random() < 0.5 else element
        targets = [] if rng.random() < 0.3 else [landed(rng) for _ in range(rng.choice([1, 1, 1, 2]))]
        says = rng.choice(SAYS)
        case |= dict(
            targets=targets,
            planned=rng.choice(HELD),
            app=rng.choice(APPS),
            context=rng.choice(CONTEXTS),
            fast=rng.random() < 0.9,
            says=says,
            text_only=says is not None and rng.random() < 0.2,
        )
    else:
        action, reason = rng.choice(REASONS)
        quick = action == "allow" and rng.random() < 0.3
        judged = quick or rng.random() < 0.3
        given = dict(action=action, reason=reason, risk=None if judged else 0.25, backend="fake", quick=quick)
        typed = rng.choice(TYPED)
        case |= dict(given=given, typed=typed, overflow=len(typed) > 3990 and rng.random() < 0.5)
    return case


# ---------------------------------------------------------------- what the gate says


class Session:
    """As much of the server's session as its gate reads."""

    def __init__(self, case: dict, yes: bool):
        self.cfg = types.SimpleNamespace(
            risk_threshold=case["threshold"],
            risk_timeout_s=0.02,
            risk_check="off" if case["off"] else "mutating",
            risk_fast_path=case["fast_path"],
        )
        self.mode = "drive" if case["live"] else "dry-run"
        self.confirmations = case["confirmations"]
        self.platform = case["platform"]
        self.held = set(case["held"])
        self.typed_line = TypedLine(case["typed"], case["overflow"])
        self.state = {"held": case["reported"] if case["reported"] is not None else "unreadable"}
        self.cmd_id = "c"
        self.yes, self.asked = yes, None

    async def label(self, *_):
        pass

    async def emit(self, *_, **__):
        pass

    async def request(self, *_, summary, **__):
        self.asked = summary
        return self.yes


class Says:
    name = "fake"

    def __init__(self, says, text_only: bool):
        self.says, self.text_only = says, text_only
        self.asked = None

    async def decide(self, questions, *, text, **_):
        self.asked = text
        match self.says:
            case "timeout":
                await asyncio.sleep(3600)
            case "unreachable":
                raise ConnectionError
            case "malformed":
                raise MalformedDecision("no answers")
            case "nothing":
                return [Answer("other", "score", score=0.0)]
            case "other":
                return [Answer("risk", "predicate", probability=0.0)]
            case score:
                return [Answer("other", "score", score=4.0), Answer("risk", "score", score=score)]


def host(platform: str) -> None:
    """The brain reads key names as on the client's computer: they are one."""
    keys.sys = types.SimpleNamespace(platform=HOSTS[platform])


def words(text: str) -> str:
    """Python names the exception; the Rust gate says what happened."""
    text = text.replace("decider failed: TimeoutError", "decider failed: timed out")
    text = re.sub(r"decider failed: \w+Error", "decider failed: unreachable", text)
    return text.replace("risk score nan", "risk score NaN")


def told(v: Verdict) -> list:
    return [v.action, words(v.reason), v.risk, words(v.backend), v.fast]


async def answer(case: dict) -> dict:
    host(case["platform"])
    cmd = Command(case["verb"], case["args"], case["raw"])
    if "given" not in case:
        decider = None if case["says"] is None else Says(case["says"], case["text_only"])
        gate = WireGate(Session(case, False), decider)
        landing = dict(targets=case["targets"], held=case["planned"], app=case["app"], allow_fast=case["fast"])
        says = told(await gate.assess(cmd, None, case["context"], **landing))
        return dict(says=says) | (dict(asked=decider.asked) if decider and decider.asked else {})
    out = {}
    for yes in (True, False):
        session = Session(case, yes)
        gate, given = WireGate(session, None), case["given"]
        v = Verdict(given["action"], given["reason"], given["risk"], 1.0, given["backend"], given["quick"])
        turn = gate.ordered_verdict(cmd, v)
        out["turn"] = told(turn)
        # The server's gate puts it in order twice. The second time can only
        # change the words of a line allowed with confirmations off.
        assert gate.ordered_verdict(cmd, turn).action == turn.action
        gate.ordered_verdict = lambda *_: turn
        end = await gate.finalize(cmd, v)
        typed = session.typed_line
        out["yes" if yes else "no"] = [end.action, words(end.reason), sorted(session.held), typed.text, typed.overflow]
        out["asked"] = session.asked
    if out["asked"] is None:
        assert out.pop("no") == out["yes"]
    return out


RUN = re.compile(r"(.)\1{99,}", re.S)


def squeeze(value):
    """A character repeated many times is written once, with how often."""
    if isinstance(value, str):
        return RUN.sub(lambda run: f"\uf8ff{run[1]}{len(run[0])}\uf8ff", value)
    if isinstance(value, list):
        return [squeeze(v) for v in value]
    return {k: squeeze(v) for k, v in value.items()} if isinstance(value, dict) else value


def denied_before(case: dict) -> bool:
    """A verdict no line can bring to `finalize`: `assess` denied its text already."""
    gate = WireGate(Session(case, False), None)
    denies = gate.text_rules(case["args"]["text"]) if case["verb"] in ("type", "el_type") else None
    return bool(denies and denies.action == "deny" and case["given"]["action"] != "deny")


def small(case: dict) -> dict:
    """Without what is as usual."""
    usual = SETTINGS | STATE | LANDING
    out = {k: v for k, v in case.items() if k not in usual or v != usual[k]}
    if "given" in out:
        out["given"] = {k: v for k, v in out["given"].items() if v != VERDICT[k]}
    if isinstance(says := out.get("says"), float) and not math.isfinite(says):
        out["says"] = str(says)  # JSON has no such number
    return out


def main() -> None:
    rng = random.Random(1206)
    cases = recorded() + [mixed(rng, assess=i % 2 == 0) for i in range(8000)]
    out, seen = [], set()
    for case in cases:
        case = SETTINGS | STATE | ({} if "given" in case else LANDING) | case
        if "given" in case:
            case["given"] |= {k: words(case["given"][k]) for k in ("reason", "backend")}
            if denied_before(case):
                continue
        key = json.dumps(case, sort_keys=True)
        if key not in seen:
            seen.add(key)
            out.append(squeeze(small(case) | dict(want=asyncio.run(answer(case)))))
    rows = ",\n".join(json.dumps(c, ensure_ascii=False, separators=(",", ":"), allow_nan=False) for c in out)
    FIXTURE.write_text(f"[\n{rows}\n]\n", encoding="utf-8")
    print(len(cases), "calls,", len(out), "cases")


if __name__ == "__main__":
    main()
