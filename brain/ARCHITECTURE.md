# The Rust brain

Freefall's brain was written in Python. It is replaced one part at a time (a
strangler fig): each part is rebuilt here, proven equal to the Python part it
replaces, switched on, and only then the Python part is deleted. The repository
works after every commit.

## Crates

An arrow means "may use". Nothing points the other way.

```
cli  ->  server  ->  live, planner, instant  ->  gate, lines  ->  pycompat
 |          |                 |                       |
 |          +-----------------+-----------------------+->  kernel, picture  ->  protocol
 +->  models, decide, speech   (adapters)  ->  http  ->  kernel
 +->  realtime                 (adapter)   ->  live, http
 +->  data                     (adapter)   ->  planner
```

| Crate | One job |
|---|---|
| `protocol` (`clients/protocol`) | The wire contract with the clients |
| `pycompat` | How Python reads text, where a safety rule depends on it |
| `kernel` | What everyone shares: frames, clock, settings, private files, secret scrubbing, the ports, and the end of the connection an app holds |
| `picture` | Pictures of a screen as pixels, for the brain and the programs: made from what a system hands over, put together, cut, made smaller, compared, JPEG |
| `lines` | The command lines a model writes: parsing, drawing, elements, links |
| `instant` | The few phrases that need no model: "scroll down", "next tab", "open example.com" |
| `gate` | Allow, ask or deny a line before it runs |
| `planner` | One task: look, ask the model, run its lines, check the result |
| `live` | An always-on conversation that acts through the same lines |
| `server` | Sessions of the apps: one app, one task store, one acting turn |
| `http` | The one HTTP client: limits, proxies, streams, WebSocket upgrades, errors without secrets |
| `models` | Adapters for models: Claude Code, Codex, HTTP vendors, the demo script |
| `decide` | Adapters for small judgments: offline words, structured output, decision APIs |
| `speech` | Hearing: voice activity, utterances, speech models on this computer or a service |
| `realtime` | Live with a service that hears, sees and speaks by itself: Gemini Live, OpenAI Realtime, Qwen Omni |
| `data` | The files of the user: notes about apps, session logs |
| `cli` | The `freefall` program. The only place that picks adapters |

## Rules

**Ports and adapters.** A part asks for a trait (`Model`, `Decider`,
`Recognizer`, `Hands`, `Journal`, `Services`) and gets it through its
constructor. The server and what it uses never name a vendor, read the
environment or open a connection on their own.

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

One thread runs every session (tokio's local runtime), so state is `Rc`,
`Cell` and `RefCell`. Never hold a borrow across an `.await`. Work that takes
more than a few milliseconds (speech recognition, decoding an image) runs in
`kernel::job::off_thread`. Dropping a future cancels it, and a `Job` is a task
that ends with its owner, so cleanup that must happen (releasing a held key)
is awaited by its owner, not left to a cancelled task.

The apps have the brain in them: they hand over two channels
(`Brain::attend`) and count as its owner without a token. An app in another
process talks over a WebSocket (`Brain::serve`, `freefall serve`). Both carry the same messages, so a session does not know
the difference.

Errors are values. `unwrap` and `expect` only where the code above proves it.
A panic in one session must not end the others.

## Dependencies

Pinned exactly in `clients/Cargo.toml`, permissive licenses only
(`clients/deny.toml`). A crate earns its place by replacing real work.

## Left out on purpose

| Python | Why |
|---|---|
| `act/*`, `capture/*` except the ring | The clients act and capture. The brain had its own copy only for `freefall run` in a terminal |
| `freefall run`, `replay`, `bench`; sessions without an app | The same: they needed the brain's own hands and eyes |
| `audio/voice.py`, the microphone source | The same: a client streams the microphone |
| `freefall update` and the feed of versions | It names the project this one was forked from, and nobody here has its signing key |
| Routines | An experiment behind a setting. A repeated task runs again from the list |
| `point/*`, the pointer models | An experiment: the element table and the model's own coordinates replaced them |
| Whisper and Canary through ONNX | Slower or less precise than the models that stay: see the benchmark in the README |
| MCP over HTTP | Agents on this computer start `freefall mcp` and talk over its standard input and output |
| The scripted stand-in for Live | It was for the Python tests |
| `bench_live.py`, `scripts/bench_*`; prices, token counts and timings of `live/*` | Only those scripts read them |
| `tasks.sqlite` | A session's tasks lived in it for as long as the brain ran. Now they are in memory |
| Settings for the brain's own capture (`fps`, `jpeg_quality`, ...) | Nothing reads them |

## Changed on purpose

What a user, a client or another program could notice. Everything else is
meant to be the same.

| Part | Here |
|---|---|
| Live | It transcribes in the first short pause, asks the model before the user is known to have finished, and runs each line as it arrives. Python did one after the other |
| Live | A reply that is stopped is interrupted, and the Claude Code process goes on. What the user says while Live starts is kept |
| Planner | A line that is refused, repeated or over a limit has no command id: only what goes to the client has one |
| Planner | When the app hides the screen or the target is gone in the middle of a reply, the turn ends and the model looks again |
| Planner | "done" that nobody can check counts only in a dry run. Letting go of the mouse always comes last |
| Server | A `client.state` replaces the one before: what it leaves out is unknown. Fields nobody knows are ignored |
| Server | A second app is told why it gets no session. Task numbers begin at a random one, so an old number names no new task |
| Speech | `warm` also runs the model once, because the first run is the slow one. A crash of the model costs one answer |
| Speech | `canary:` and `whisper:` models are refused with one sentence that says what to pick |
| Instant commands | They are read by words, one command at a time. "press comma" and "press plus" work, accents are optional |
| Program | Options are written in full. A language nobody knows is an error at the start |
| MCP | `freefall mcp` finds the running brain by itself, on whichever port it listens |
| Doctor | It reports what the settings pick, what stops that and how to fix it, instead of every possible key |
