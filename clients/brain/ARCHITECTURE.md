# The Rust brain

Freefall's brain was written in Python. It is replaced one part at a time (a
strangler fig): each part is rebuilt here, proven equal to the Python part it
replaces, switched on, and only then the Python part is deleted. The repository
works after every commit.

## Crates

An arrow means "may use". Nothing points the other way.

```
cli  ->  server  ->  live, planner  ->  gate, lines  ->  pycompat
 |          |             |                 |
 |          +-------------+-----------------+->  kernel  ->  protocol
 +->  models, speech, decide  (adapters)    ->  kernel
```

| Crate | One job |
|---|---|
| `protocol` (`clients/protocol`) | The wire contract with the clients |
| `pycompat` | How Python reads text, where a safety rule depends on it |
| `kernel` | What everyone shares: frames, clock, settings, secret scrubbing, and the ports |
| `lines` | The command lines a model writes: parsing, drawing, elements, links |
| `gate` | Allow, ask or deny a line before it runs |
| `planner` | One task: look, ask the model, run its lines, check the result |
| `live` | An always-on conversation that acts through the same lines |
| `models` | Adapters for models: Claude Code, Codex, HTTP vendors, the demo script |
| `decide` | Adapters for small judgments: offline words, structured output, decision APIs |
| `speech` | Hearing: voice activity, utterances, speech models on this computer or a service |
| `server` | Sessions over the WebSocket: one app, one task store, one acting turn |
| `cli` | The `freefall` binary. The only place that picks adapters |

## Rules

**Ports and adapters.** A part asks for a trait (`Model`, `Decider`,
`Recognizer`, `LiveBackend`, `Hands`) and gets it through its constructor. No
crate below `cli` names a vendor, reads the environment or opens a socket on
its own.

**One reason to change.** A module does one thing and says so in its first
line. A type that needs "and" in that sentence is two types. The Python
`Session` and `Brain` classes are not copied: they are split by the job each
group of methods does.

**Tests first.** The Python tests are the specification. For each behaviour:
port its test, watch it fail, make it pass, then clean up. A test checks what
the part does, through its public interface, with the stand-ins in
`kernel::testing`. Time is tokio's paused clock, never a real sleep. Pure text
rules are compared with fixtures generated from the Python code.

**Say it once.** Before writing a helper, look in `kernel`, `lines` and
`pycompat`. Wording shown to the user or sent to a model lives in one place.

**Only what is used.** A setting, a branch or an option nobody can reach is not
ported. The list below says what was left out and why.

**Everything is English**: names, comments, messages, tests and docs. The
exceptions are data: words a user may say or a button may show in another
language (stop words, risk words, shortcuts) and phrases in speech tests.

**Comments say why**, not what. A rule that exists because something went wrong
keeps that reason in one line.

## Runtime

One thread runs every session (a tokio `LocalSet`), so state is `Rc`, `Cell`
and `RefCell`. Never hold a borrow across an `.await`. Work that takes more
than a few milliseconds (speech recognition, decoding an image) runs in
`spawn_blocking`. Dropping a future cancels it, so cleanup that must happen
(releasing a held key) is awaited by its owner, not left to a cancelled task.

Errors are values. `unwrap` and `expect` only where the code above proves it.
A panic in one session must not end the others.

## Dependencies

Pinned exactly in `clients/Cargo.toml`, permissive licenses only
(`clients/deny.toml`). A crate earns its place by replacing real work.

## Left out on purpose

| Python | Why |
|---|---|
| `act/*`, `capture/*` except the ring | The clients act and capture. The brain had its own copy only for `freefall run` in a terminal |
| `audio/voice.py`, the microphone source | The same: a client streams the microphone |
| `bench_live.py`, `scripts/bench_*` | Replaced by the benchmark in `benchmarks/` |
| Settings for the brain's own capture (`fps`, `jpeg_quality`, ...) | Nothing reads them |
