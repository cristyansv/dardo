"""Claude plan provider: plans through the user's own Claude Code CLI.

`claude-code:<model>` runs the `claude` CLI the user already installed and
signed in with, in print mode (`claude -p`) with stream-json in and out, so
someone with a Claude plan can run Freefall without an API key. The model
writes Freefall command lines as plain text, exactly like the `anthropic:`
provider, and every line goes through the same LineParser, safety gate and
mode (dry-run, background, drive) as any other provider.

What Freefall does and does not do here:

- It finds `claude` in the usual install folders, then absolute PATH folders,
  or takes an absolute `FREEFALL_CLAUDE_BIN`. The file and its folder must be
  owned by root or the user and not writable by others (the same check as the
  Codex CLI). It never installs or downloads it.
- It never reads, copies or forwards the user's Claude credentials. It only
  runs the CLI, which signs in by itself. The CLI gets a trimmed environment
  with no API keys, so it uses the user's own sign-in, never a key the brain holds.
- Claude Code runs locked down: no built-in tools (`--tools ""`), no MCP
  servers (`--strict-mcp-config` with none given), no user or project settings
  (so no hooks or plugins from them), no slash commands or skills, no saved
  session, and an empty folder as working folder. If Claude Code reports any
  tool or MCP server anyway, the step fails closed.

Each `stream()` call is one fresh `claude -p` process with one turn: the brain
sends the full system prompt and context every turn, so nothing is kept in
Claude Code between turns.
"""

from __future__ import annotations

import asyncio
import json
import os
import tempfile
from pathlib import Path
from typing import Any, AsyncIterator, Sequence

from . import chatgpt
from .base import Frame, Message, ProviderError, StreamTiming, ToolSpec

DEFAULT_MODEL = "claude-sonnet-5-5"
SIGN_IN_HINT = "Run `claude` once in Terminal and sign in with your Claude account."
INSTALL_HINT = (
    "Freefall could not find a trusted Claude Code CLI. Install it yourself (see claude.com/claude-code), "
    "run `claude` once to sign in, or set FREEFALL_CLAUDE_BIN to its absolute path."
)
# Folder for Claude Code's own settings; never a key.
_EXTRA_ENV = ("CLAUDE_CONFIG_DIR",)
# How long one turn may take before it is abandoned.
TURN_TIMEOUT_S = 120.0


def find_claude(config: Any = None, env: dict[str, str] | None = None, home: Path | None = None) -> str | None:
    """Absolute path to the user's Claude Code CLI, or None. Looks only; never installs."""
    if chatgpt.ownership_issue():
        return None
    env = os.environ if env is None else env
    explicit = (getattr(config, "claude_bin", "") or env.get("FREEFALL_CLAUDE_BIN") or "").strip()
    if explicit:
        p = os.path.expanduser(explicit)
        return chatgpt.trusted_executable(p) if os.path.isabs(p) else None
    seen: set[str] = set()
    for folder in [*chatgpt._candidate_dirs(home or Path.home()), *chatgpt._path_dirs(env)]:
        if folder in seen or not chatgpt._safe_owner(Path(folder)):
            continue
        seen.add(folder)
        found = chatgpt.trusted_executable(os.path.join(folder, "claude"))
        if found:
            return found
    return None


def child_env(claude: str, env: dict[str, str] | None = None, home: Path | None = None) -> dict[str, str]:
    """The Codex provider's trimmed environment (no API keys, trusted PATH only),
    plus where Claude Code keeps its own settings."""
    env = os.environ if env is None else env
    out = chatgpt.child_env(claude, env, home)
    out.update({k: env[k] for k in _EXTRA_ENV if k in env})
    return out


def argv(claude: str, model: str, system: str) -> list[str]:
    """The locked-down print-mode command line for one turn."""
    return [
        claude,
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--tools",
        "",
        "--strict-mcp-config",
        "--setting-sources",
        "",
        "--disable-slash-commands",
        "--no-session-persistence",
        "--model",
        model,
        "--system-prompt",
        system,
    ]


def build_turn(messages: list[Message], images: Sequence[Frame]) -> tuple[str, dict]:
    """(system prompt, one stream-json user message). Print mode takes user
    turns only, so earlier turns are folded into the text as a transcript;
    images go before the text, as for the Anthropic API."""
    system = "\n\n".join(m.content for m in messages if m.role == "system")
    convo = [m for m in messages if m.role != "system"]
    last = convo[-1].content if convo and convo[-1].role == "user" else ""
    earlier = convo[:-1] if last else convo
    text = last
    if earlier:
        history = "\n\n".join(f"[{m.role}]\n{m.content}" for m in earlier)
        text = f"Earlier in this conversation:\n\n{history}\n\n[user]\n{last}".rstrip()
    blocks: list[dict] = [
        {"type": "image", "source": {"type": "base64", "media_type": f.mime, "data": f.b64()}} for f in images
    ]
    blocks.append({"type": "text", "text": text or "Continue."})
    return system, {"type": "user", "message": {"role": "user", "content": blocks}}


class ClaudeCodeProvider:
    supports_images = True
    supports_audio_in = False

    def __init__(self, model: str, config: Any = None):
        self.model = model or DEFAULT_MODEL
        self.name = f"claude-code:{self.model}"
        self._config = config
        self.timing = StreamTiming()
        self._workdir = tempfile.mkdtemp(prefix="freefall-claude-")

    async def stream(
        self,
        messages: list[Message],
        *,
        images: Sequence[Frame] = (),
        tools: Sequence[ToolSpec] = (),
        max_tokens: int = 800,
    ) -> AsyncIterator[str]:
        self.timing = StreamTiming()
        claude = find_claude(self._config)
        if not claude:
            raise ProviderError(INSTALL_HINT)
        system, turn = build_turn(messages, images)
        try:
            proc = await asyncio.create_subprocess_exec(
                *argv(claude, self.model, system),
                stdin=asyncio.subprocess.PIPE,
                stdout=asyncio.subprocess.PIPE,
                stderr=asyncio.subprocess.PIPE,
                env=child_env(claude),
                cwd=self._workdir,
                limit=16 << 20,
            )
        except OSError as exc:
            raise ProviderError(f"could not start Claude Code: {exc.strerror or exc}") from exc
        try:
            assert proc.stdin and proc.stdout
            proc.stdin.write((json.dumps(turn) + "\n").encode())
            await proc.stdin.drain()
            proc.stdin.close()
            async with asyncio.timeout(TURN_TIMEOUT_S):
                async for raw in proc.stdout:
                    if not raw.strip():
                        continue
                    try:
                        ev = json.loads(raw)
                    except ValueError:
                        continue
                    kind = ev.get("type")
                    if kind == "system" and ev.get("subtype") == "init":
                        self.timing.mark_headers()
                        if ev.get("tools") or ev.get("mcp_servers"):
                            raise ProviderError("Claude Code started with tools or MCP servers on; refusing to plan")
                    elif kind == "stream_event":
                        e = ev.get("event") or {}
                        et = e.get("type")
                        if et == "content_block_delta":
                            delta = e.get("delta") or {}
                            if delta.get("type") == "text_delta" and delta.get("text"):
                                self.timing.mark_token()
                                yield delta["text"]
                        elif et == "content_block_start" and (e.get("content_block") or {}).get("type") == "tool_use":
                            raise ProviderError("Claude Code tried to use a tool; the step stops")
                        elif et == "message_start":
                            usage = (e.get("message") or {}).get("usage") or {}
                            self.timing.input_tokens = usage.get("input_tokens")
                        elif et == "message_delta":
                            self.timing.output_tokens = (e.get("usage") or {}).get("output_tokens")
                        elif et == "message_stop":
                            # The reply is complete; what follows is bookkeeping.
                            self.timing.mark_done()
                            return
                    elif kind == "result":
                        if ev.get("is_error"):
                            raise ProviderError(_result_error(ev))
                        self.timing.mark_done()
                        return
            err = (await proc.stderr.read()).decode(errors="replace") if proc.stderr else ""
            raise ProviderError(_exit_error(err))
        except TimeoutError as exc:
            raise ProviderError(f"Claude Code gave no answer within {TURN_TIMEOUT_S:.0f} s") from exc
        finally:
            if proc.returncode is None:
                try:
                    proc.kill()
                except ProcessLookupError:
                    pass
            try:
                async with asyncio.timeout(5):
                    await proc.wait()
            except (TimeoutError, ProcessLookupError):
                pass


def _signed_out(text: str) -> bool:
    low = text.lower()
    return any(w in low for w in ("login", "logged in", "log in", "sign in", "signed in", "auth"))


def _result_error(ev: dict) -> str:
    text = str(ev.get("result") or ev.get("subtype") or "error")
    if _signed_out(text):
        return f"Claude Code is not signed in. {SIGN_IN_HINT}"
    return f"Claude Code error: {text[:300]}"


def _exit_error(stderr: str) -> str:
    if _signed_out(stderr):
        return f"Claude Code is not signed in. {SIGN_IN_HINT}"
    return "Claude Code ended without an answer" + (f": {stderr.strip()[:300]}" if stderr.strip() else "")


class ClaudeCodeSession:
    """One `claude -p` process kept for several turns (Live mode, local change).

    The planner above starts a process per step and keeps nothing in Claude
    Code between steps. Live talks in short steps, and starting the CLI is
    about half of each one, so here the process stays: it is started ahead
    (`start`), every `ask` is one more user message on its stdin, and Claude
    Code keeps the conversation, earlier screenshots included, until `close`.
    The caller starts a new one after a number of turns.

    The same boundary as the planner: the user's own CLI with its own sign-in,
    a trimmed environment with no API keys, no tools, MCP servers, settings,
    slash commands or saved session, an empty working folder, and a turn that
    fails closed if a tool turns up. A turn that is cancelled or fails leaves
    the process unusable: it is stopped, and `usable` says so.
    """

    def __init__(self, model: str, system: str, config: Any = None):
        self.model = model or DEFAULT_MODEL
        self.system = system
        self._config = config
        self.proc: asyncio.subprocess.Process | None = None
        self.turns = 0
        self.timing = StreamTiming()
        self._busy = False
        self._broken = False
        self._checked = False  # the init event was seen and showed no tools
        self._workdir = ""

    @property
    def usable(self) -> bool:
        return self.proc is not None and self.proc.returncode is None and not self._broken and not self._busy

    async def start(self) -> None:
        claude = find_claude(self._config)
        if not claude:
            raise ProviderError(INSTALL_HINT)
        self._workdir = tempfile.mkdtemp(prefix="freefall-claude-")
        try:
            self.proc = await asyncio.create_subprocess_exec(
                *argv(claude, self.model, self.system),
                stdin=asyncio.subprocess.PIPE,
                stdout=asyncio.subprocess.PIPE,
                stderr=asyncio.subprocess.PIPE,
                env=child_env(claude),
                cwd=self._workdir,
                limit=16 << 20,
            )
        except OSError as exc:
            raise ProviderError(f"could not start Claude Code: {exc.strerror or exc}") from exc

    async def ask(self, blocks: list[dict]) -> AsyncIterator[str]:
        """One turn: `blocks` are the content of one user message (image
        blocks first, then text). Yields the reply's text as it arrives."""
        if not self.usable:
            raise ProviderError("Claude Code session is not available")
        proc = self.proc
        assert proc is not None and proc.stdin and proc.stdout
        self._busy = True
        self.timing = StreamTiming()
        finished = False
        try:
            turn = {"type": "user", "message": {"role": "user", "content": blocks}}
            proc.stdin.write((json.dumps(turn) + "\n").encode())
            await proc.stdin.drain()
            async with asyncio.timeout(TURN_TIMEOUT_S):
                async for raw in proc.stdout:
                    if not raw.strip():
                        continue
                    try:
                        ev = json.loads(raw)
                    except ValueError:
                        continue
                    kind = ev.get("type")
                    if kind == "system" and ev.get("subtype") == "init":
                        self.timing.mark_headers()
                        if ev.get("tools") or ev.get("mcp_servers"):
                            raise ProviderError("Claude Code started with tools or MCP servers on; refusing to plan")
                        self._checked = True
                    elif kind == "stream_event":
                        e = ev.get("event") or {}
                        et = e.get("type")
                        if et == "content_block_delta":
                            delta = e.get("delta") or {}
                            if delta.get("type") == "text_delta" and delta.get("text"):
                                self.timing.mark_token()
                                yield delta["text"]
                        elif et == "content_block_start" and (e.get("content_block") or {}).get("type") == "tool_use":
                            raise ProviderError("Claude Code tried to use a tool; the step stops")
                        elif et == "message_start":
                            usage = (e.get("message") or {}).get("usage") or {}
                            self.timing.input_tokens = usage.get("input_tokens")
                        elif et == "message_delta":
                            self.timing.output_tokens = (e.get("usage") or {}).get("output_tokens")
                    elif kind == "result":
                        # Unlike the one-step provider, the turn ends here, not at
                        # message_stop: the next message must find stdout drained.
                        if ev.get("is_error"):
                            raise ProviderError(_result_error(ev))
                        if not self._checked:
                            raise ProviderError("Claude Code did not report how it started; refusing to plan")
                        self.timing.mark_done()
                        self.turns += 1
                        finished = True
                        return
            err = (await proc.stderr.read()).decode(errors="replace") if proc.stderr else ""
            raise ProviderError(_exit_error(err))
        except TimeoutError as exc:
            raise ProviderError(f"Claude Code gave no answer within {TURN_TIMEOUT_S:.0f} s") from exc
        finally:
            self._busy = False
            if not finished:
                # Cancelled, failed or closed mid-turn: what is left on stdout
                # belongs to that turn, so this process takes no other.
                self._broken = True
                await self.close()

    async def close(self) -> None:
        proc, self.proc = self.proc, None
        if proc is None:
            return
        if proc.returncode is None:
            try:
                proc.kill()
            except ProcessLookupError:
                pass
        try:
            async with asyncio.timeout(5):
                await proc.wait()
        except (TimeoutError, ProcessLookupError):
            pass


def image_block(frame: Frame) -> dict:
    return {"type": "image", "source": {"type": "base64", "media_type": frame.mime, "data": frame.b64()}}


def create(model: str, config) -> ClaudeCodeProvider:
    return ClaudeCodeProvider(model, config)
