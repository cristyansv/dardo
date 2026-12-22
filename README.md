<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/freefall-logo-dark.png">
    <img src="assets/freefall-logo-light.png" alt="Freefall" width="320">
  </picture>
</p>

<p align="center">Tell your computer what to do. It looks at the screen, clicks, types, and checks that it worked.</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/box-dark.png">
    <img src="assets/box-light.png" alt="The box of Freefall with a task it is doing, its steps, and the last tasks" width="360">
  </picture>
</p>

Freefall is an agent for your computer that you talk to. It can think with the
Claude or ChatGPT plan you already have, with an API key, or with a model on
your own computer.

This is [Freefall by Walid Boulanouar](https://github.com/walidboulanouar/freefall),
written again in Rust. The original is a Swift app with a Python program beside
it. Here everything is one program of 32 MB, it hears you with a speech model on
your own computer, and it can talk with you all the time through Claude Code,
without an API key. [What is different](DIFFERENCES.md).

- [Start](#start)
- [What it may do](#what-it-may-do)
- [Who thinks](#who-thinks)
- [How it hears you](#how-it-hears-you)
- [What leaves your computer](#what-leaves-your-computer)
- [What it asks first](#what-it-asks-first)
- [Numbers](#numbers)
- [In a terminal, and for other agents](#in-a-terminal-and-for-other-agents)
- [Windows and Linux](#windows-and-linux)
- [The code](#the-code)

## Start

You need a Mac with Apple silicon and macOS 14 or later,
[Rust](https://rustup.rs) 1.92 or later, and Apple's command line tools
(`xcode-select --install`). There is nothing to download ready-made.

```sh
git clone https://github.com/manurueda/freefall-rs
cd freefall-claude-code
mac/program/package/build.sh
open target/package/Freefall.app
```

The first steps in the app ask for the rest: who thinks, who may see your
screen, the three permissions of macOS (Screen Recording, Accessibility,
Microphone) and how it hears you.

- Hold **⌃Space**, say what you want, and let go. Where ⌃Space switches the
  keyboard it is ⌃⇧Space.
- **⇧⌘Space** opens the box, to write it.
- **Esc twice** stops everything.
- Turn **Live** on to talk without holding a key.

macOS ties the permissions to the signature of an app, so it asks again after
each build. With a signature that stays the same it does not:

```sh
mac/program/package/local-identity.sh      # once: an identity for this Mac
SIGN=local mac/program/package/build.sh
```

## What it may do

| Mode | |
|---|---|
| Dry run | It plans every step and shows where it would act. It does nothing |
| Background | It works in your apps without your mouse, so you can go on with yours |
| Guide | It explains, points and draws on your screen. It never acts |
| Drive | It uses your mouse and keyboard. You have to allow it in Settings first |

It can see the whole screen, or only one app that you pick. Then it sees
nothing else, and it acts nowhere else.

## Who thinks

| You have | The model | It needs |
|---|---|---|
| A Claude plan | `claude-code:claude-opus-5-6` | [Claude Code](https://code.claude.com), signed in |
| A ChatGPT plan | `chatgpt:default` | [Codex CLI](https://github.com/openai/codex), signed in |
| A key | `openai:`, `anthropic:`, `gemini:`, `openrouter:`, `deepseek:` or `vercel:`, and a model | The key, in Settings or in the environment |
| A model of your own | `ollama:`, `lmstudio:`, `vllm:` or `openai-compatible:`, and a model that sees pictures | Its server, running |

If you pick none, Freefall uses the first that works. With a plan it starts
`claude` or `codex` as you would, and never reads how you are signed in. What a
plan may be used for is in its terms: read them.

## How it hears you

Speech becomes text on your computer, with one of these. You download it in the
app.

| | Size | Languages | Wrong words | Short orders, wrong words | Time to text |
|---|---:|---:|---:|---:|---:|
| Cohere Transcribe Nano, the default | 481 MB | 14 | 5.2 % | 13.4 % | 0.06 s |
| Parakeet Ultra | 667 MB | 25 | 6.9 % | 19.4 % | 0.04 s |
| Parakeet v3 | 670 MB | 25 | 9.2 % | 25.4 % | 0.04 s |

These are orders to a computer in Spanish from Spain, and the short ones have
one or two words. [BENCHMARKS.md](BENCHMARKS.md) has the other engines that were
tried. Cohere has to be told which language you speak, and Parakeet hears it by
itself. You can also use a service (`openai:`, `groq:`, `gemini:`, `deepseek:`),
or a whisper.cpp server of yours (`whisper-local`) for more languages.

**Live** keeps listening. With a Claude plan the brain hears you on your
computer and Claude Code answers. With a key it can be a service that hears,
sees and speaks by itself: `gemini-live:`, `openai-realtime:` or `qwen:`.

## What leaves your computer

| | Who gets it |
|---|---|
| What you ask for, pictures of the screen and the text in it | Who thinks. Nobody, with a model on your computer |
| Your voice | Nobody, with a speech model on your computer. Else that service |
| A step that may be risky, with a picture | Who judges it: your computer, or OpenAI if you gave its key |
| Anything else | Nobody. There are no statistics, no reports and no search for updates |

- The app names everybody who gets something, and asks before the first picture
  leaves. It asks again when you pick a model of somebody else.
- A password field is black in the pictures, and never read. When the app cannot
  tell whether you are in one, no picture leaves at all. A field that an app
  does not call a password field cannot be known.
- Keys that you save go to the login keychain. Your settings, your last tasks
  and what it remembers of you are files that only you can read, in
  `~/Library/Application Support/Freefall` and `~/.freefall`, and you can delete
  them in Settings.

## What it asks first

It asks before it sends, deletes or pays for something, and before it types a
password. If you do not answer in time, that is a no. You can turn these
questions off, and then it still asks before it quits an app or closes a
window. It never locks the Mac, logs you out or forces an app to quit.

While it uses your mouse and keyboard it stops when you touch them, and lets go
of whatever it held.

At the end it looks at the screen once more. If it cannot see that it worked, it
says "Done, but I could not confirm it".

An agent that reads a screen can be fooled by what is written there. Do not
leave it alone with something you would not want done.

## Numbers

The same tasks with this brain and with the one in Python, on one Mac (M3 Max),
with the same model (`claude-opus-5-5` through Claude Code) and the same speech
model. Times are medians.

| | Rust | Python |
|---|---:|---:|
| Typed tasks done right | 24 of 24 | 24 of 24 |
| First action after you ask | 0.97 s | 1.32 s |
| The screen is as you asked | 2.3 s | 3.1 s |
| Questions to you in those 24 tasks | 8 | 28 |
| It says it is done | 5.7 s, after a last look | 5.0 s, without one |
| Spoken orders in Live done right | 27 of 30 | 25 of 30 |
| The brain is ready after its start | 0.02 s | 0.12 s |
| The app on your disk | 32 MB | 324 MB |

How all of this was measured, and what was not, is in
[BENCHMARKS.md](BENCHMARKS.md).

## In a terminal, and for other agents

The app is also a command. Give it a short name:

```sh
alias freefall=/Applications/Freefall.app/Contents/MacOS/Freefall   # where you put it
freefall doctor                       # what works here, and what to fix
freefall speech-model                 # the speech models, and which are here
freefall notes add Mail "Sign with my first name"
freefall help
```

Other agents can use Freefall as an MCP server, over standard input and output.
They reach the app that is open, with the mode and the permissions you gave it:

```sh
claude mcp add freefall -- /Applications/Freefall.app/Contents/MacOS/Freefall mcp
```

To build a front end of your own, `freefall serve` opens the brain at
`ws://127.0.0.1:8765/v1/session`, for this computer only. What they say to each
other is in [protocol](protocol/README.md).

What the app does not show can be set in `~/.config/freefall/config.toml`, for the
app and for the command:

```toml
live_provider = "claude-code:claude-opus-5-6"
local_stt = "cohere:transcribe-2-nano"
stt_language = "es"
max_seconds = 120                      # how long a task may take
allowed_providers = ["openai"]         # whose models another agent may pick
```

Every setting, with what it does, is in
[brain/kernel/src/config.rs](brain/kernel/src/config.rs).

## Windows and Linux

There is a program for the terminal of [Windows](windows/README.md) and one for
[Linux](linux/README.md), with the same brain and without voice. They compile,
and what they decide is tested, but **nobody has run them on a real Windows or
Linux desktop yet**. Drive mode is not offered there until somebody has.

## The code

One Rust workspace. [ARCHITECTURE.md](ARCHITECTURE.md) says what is where and
which rules it keeps.

```sh
./check.sh        # format, lints and 1,900 tests: no network, no real screen
```

If you want to change something, read [CONTRIBUTING.md](CONTRIBUTING.md). If you
find a way around the safety checks, read [SECURITY.md](SECURITY.md).

## Thanks

- [Walid Boulanouar](https://github.com/walidboulanouar/freefall) and everybody
  who sent changes to Freefall. What it does, how it draws, its protocol and
  most of its safety rules come from there.
- aievolutionpl's
  [Voice-control-agent](https://github.com/aievolutionpl/Voice-control-agent)
  (MIT), for the keys of Windows.
- Cohere (Apache 2.0), NVIDIA and Moondream (CC BY 4.0) for the speech models,
  and melser, istupakov and Olicorne for making ONNX files of them.

[MIT](LICENSE), as the original.
