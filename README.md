<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/freefall-logo-dark.png">
    <img src="assets/freefall-logo-light.png" alt="Freefall" width="320">
  </picture>
</p>

<p align="center">Tell your Mac what to do. It looks at the screen, clicks, types, and checks that it worked.</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/stage-dark.png">
    <img src="assets/stage-light.png" alt="It answers a mail. Beside its pointer the words light up as it writes them" width="760">
  </picture>
</p>

Freefall is an open-source agent for your computer that you talk to. It hears you
with a speech model on your own Mac, and it thinks with the Claude or ChatGPT
plan you already have, with an API key, or with a model of your own.

This is an independent rewrite in Rust of
[Freefall by Walid Boulanouar](https://github.com/walidboulanouar/freefall): one
program of 32 MB in place of a Swift app with a Python program beside it.
[What is different](DIFFERENCES.md).

## Install

You need a Mac with Apple silicon, macOS 14 or later, and a paid Claude plan: Pro
or more.

1. **Get it.** Download
   [Freefall for Mac](https://github.com/manurueda/freefall-rs/releases/latest/download/Freefall-for-Mac.zip).
   In your Downloads, double-click it if it is still a zip, and drag Freefall to
   Applications.
2. **Open it.** The first time, macOS says that it came from the internet and that
   Apple found nothing bad in it. Click **Open**.
3. **Click Allow** on its first page. One after another, macOS asks whether
   Freefall may hear you, click and type for you, and see your screen. When it
   offers **Quit & Reopen**, take it: Freefall comes back by itself. If you have no
   Claude Code yet, the page gets it first, and you sign in to your Claude plan in
   the browser.

Meanwhile its speech model comes, 481 MB: under its icon in the menu bar it says
how far it is. When it is here, say "open Notes". From here on Freefall keeps
itself up to date.

So far it has run on one Mac (M3 Max, macOS 27). If it does not work on yours,
open an [issue](https://github.com/manurueda/freefall-rs/issues).

### Let Claude install it

Paste this into Claude Code, or into any agent with a terminal on your Mac:

```text
Install Freefall on this Mac. Follow the "Steps for an agent" in
https://raw.githubusercontent.com/manurueda/freefall-rs/main/README.md
and tell me what only I can do.
```

#### Steps for an agent

Go through them in order, and stop where one fails.

1. **See that the Mac fits.** `uname -m` says `arm64`, and
   `sw_vers -productVersion` says 14 or later. If `/Applications/Freefall.app` is
   there already, go on with step 4: it keeps itself up to date.
2. **Get it, and check who signed it.** Go on only if the last line is
   `signed by its author, checked by Apple`.

   ```sh
   dir=$(mktemp -d)
   curl -fsSL -o "$dir/Freefall.zip" https://github.com/manurueda/freefall-rs/releases/latest/download/Freefall-for-Mac.zip
   ditto -x -k "$dir/Freefall.zip" "$dir"
   codesign --verify --strict -R='identifier "io.github.manurueda.freefall" and anchor apple generic and certificate leaf[subject.OU] = E7DSAREY76 and notarized' "$dir/Freefall.app" && echo "signed by its author, checked by Apple"
   ```

3. **Put it in its place.** `mv "$dir/Freefall.app" /Applications/`
4. **See that Claude Code is there.** `claude auth status` says whether somebody
   is signed in. Without Claude Code, install it with
   `curl -fsSL https://claude.ai/install.sh | bash`. If nobody is signed in, ask the
   user to run `claude auth login`: only they can sign in, in their browser.
5. **Open it.** `open /Applications/Freefall.app`
6. **Tell the user what is theirs to do.** On the first page they click **Allow**,
   and say yes each time macOS asks: Microphone, Accessibility, and Screen &
   System Audio Recording. When macOS offers **Quit & Reopen**, they take it.
   Never try to give these permissions for them.
7. **Check it.** `/Applications/Freefall.app/Contents/MacOS/Freefall doctor` says
   what is ready and what is missing.

When it is ready, the user says "open Notes", and Notes opens.

### From source

You need [Rust](https://rustup.rs) 1.92 or later and Apple's command line tools
(`xcode-select --install`).

```sh
git clone https://github.com/manurueda/freefall-rs
cd freefall-rs
SIGN=local mac/program/package/build.sh
open target/package/Freefall.app
```

`SIGN=local` signs the app with a certificate made for your Mac, in a keychain of
its own. With it macOS keeps the permissions you gave when you build again. A
release has another signature, so your own build tells you when there is one and
does not take it.

## Use

Just talk. It listens from the start, your words become text on your Mac, and it
begins a moment after you stop. What needs no thinking happens at once: "scroll
down", "a bit further up", "next tab", "go to the budget tab", "type I'll be late
and send it", "take a screenshot".

- **Live**, in the menu bar, is that listening. Press **Control twice** to mute it,
  and twice again to unmute it. "Mute" and "deja de escuchar" mute it too. To say
  one thing while it is muted, keep Control down the second time. While another app
  uses the microphone, as on a call, it hears nothing and says so, and it listens
  again by itself afterwards, or at once with Control twice. A MacBook with its lid
  closed turns its own microphone off: then it needs a headset, and says so.
- **Background**, below it, is for working behind your windows while you go on with
  your mouse and keyboard. Some apps ignore clicks while they are behind. Without
  it, it uses your mouse and keyboard, and stops when you touch them. The two
  switches have nothing to do with each other: you can have both.
- **My words**, in the settings, are the names it should know: your products,
  people, places. It hears them better then, and writes them as you do. You can
  also say "learn Supabase". If it got one wrong, say so, and that one is gone.
  The names of your apps, and of the tabs and windows that are open, it knows by
  itself.
- **History**, in the settings, has the last 200 things you asked for, by day: what
  was done for each, how long it took, and why, if it did not work. **Copy** gives
  you that as text, for a report. It begins empty when the app starts, unless it
  may keep what you ask.
- **A long request** gets a list at the top right of the screen: its parts, crossed
  off one by one. What you add while it works joins the list, and it is not done
  before all of it is. A part that needs your word waits for you.
- **What you ask for while it is at something** waits there in a colour of its own,
  also when there is no list, until its turn comes. Hide it, and it is still done;
  say "not the court" and it is not.
- **Without internet** its arrow is red, with a small sign beside it. It still
  hears you, and does what needs no thinking. The rest waits, and it goes on when
  the internet is back. When Claude is slow to answer, it says that it heard you,
  and what you say meanwhile is added.
- "**Stop**", or **Esc twice**, stops everything. When nothing runs and you are
  talking, as on a phone call, Esc twice mutes the microphone, and Esc twice again
  unmutes it.
- "**Cancel**" stops everything, too, and then says no to what the app in front of
  you asks, such as whether a tab may close. When something was running, you may
  have meant that alone: then a question that you can write in stays until you say
  it again.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/box-dark.png">
    <img src="assets/box-light.png" alt="Its menu: Live and Background, each with what it does, the tokens of today, the settings with the version, and Quit" width="380">
  </picture>
</p>

## Models

There is nothing to choose. Claude Code with Sonnet 5.6 thinks and talks with
you, and Cohere Transcribe Nano (14 languages) writes down what you say, on your
Mac. For another one there is `~/.config/freefall/config.toml`:

```toml
provider = "chatgpt:default"        # thinks
live_provider = "off"               # talks with you in Live
stt = "parakeet:ultra"              # writes down what you say, in 25 languages
```

| You have | `provider` | Needs |
|---|---|---|
| A Claude plan | `claude-code:claude-sonnet-5-6` | [Claude Code](https://code.claude.com), which the app gets for you |
| A ChatGPT plan | `chatgpt:default` | [Codex CLI](https://github.com/openai/codex), signed in |
| A model of your own | `ollama:`, `lmstudio:`, `vllm:` or `openai-compatible:` | A model that sees pictures |
| An API key | `openai:`, `anthropic:`, `gemini:`, `openrouter:`, `deepseek:` or `vercel:` | `freefall serve`, with the key in its environment |

With a plan, Freefall starts `claude` or `codex` as you would, and never reads
how you are signed in. Check that the terms of your plan allow it.

## Privacy

- Your screen and what you ask go to the model you picked, and to nobody with a
  model on your computer. The app names everybody who gets something, and asks
  before the first picture leaves.
- In Live, a picture of the screen can go to Claude as soon as you begin to talk,
  before your words are there: Claude takes longer to read it than to read them.
  That is so after an order that was about the screen, while the screen keeps
  still. Mute the microphone, or turn Live off, and none goes.
- When you ask for a tab and none has that name, your model gets the names of the
  tabs and windows that you have open, at most 40, to find the one you mean. The
  same for an app: when none is called just so, it gets the names of up to five that
  are called nearly so.
- Your Mac judges which steps are risky, unless you name a model for that
  (`decider`).
- Your voice stays on your Mac, unless you pick a service to hear you.
- There are no statistics and no reports.
- The app keeps itself up to date. Every two minutes, and when you open its menu or
  its settings, it asks GitHub for its latest release, with nothing about you or
  your Mac in the question, and takes it only with the signature of the one you
  have. `updates = false` in `~/.config/freefall/config.toml` turns that off.
- Password fields are black in the pictures and never read. A field that its app
  does not call a password field cannot be known.
- Settings and memory are files that only you can read, in
  `~/Library/Application Support/Freefall`. The history is in no file, unless you
  turn on the record below. **Delete all**, at the bottom of the history, deletes
  the history, the memory, your notes about apps, the diary, the record, what is
  recorded of your voice, and the list of tasks that an older version kept.
- The diary is `diary.txt` in the same folder. When something does not work, it
  says what happened and when: that it heard 15 letters, and never which.
- **Keep what I ask and what came of it, for 14 days** in the settings is off until
  you turn it on. Then `record.jsonl` in `~/.freefall` has a line for each order:
  your words as they were understood, the app in front, what was done, what came of
  it and how long that took. `freefall tried` finds in it what did not work. It never
  leaves your Mac. Of what Freefall typed, and of what you say about a password, a
  key or a code, it only has the number of letters. Of the screen it has how much of
  it changed, and never a picture. A password that you say without calling it one is
  in it, unless it was typed into a password field. Turn the switch off, and the
  record is deleted.
- **Record my voice, for 7 days** in the settings is off until you turn it on. It
  is there to find out what the speech model misheard. While it is on, each phrase
  is kept in the folder `voice`, beside the diary: its sound with the second before
  it, the words that were understood, and the name of the microphone. Whoever talks
  near you is in it, too. Nothing of it leaves your Mac, and the menu says that it is
  on. Each phrase goes after 7 days, and its sound before that when all of them take
  more than 1 GB. **Delete**, under the switch, and **Delete all** take them at once.
  What a model hears by itself in Live, such as Gemini, is not recorded.

## Safety

- What you ask for is done: say "send it", and it is sent, without a question.
- It does not ask for permission. When it is about to send, delete, close or sign
  in to something you did not name, it says so in plain words, in English or
  Spanish as you talk, and counts down: 3, 2, 1. Say anything but "yes", or press
  Esc, and it does not happen. After "wait, save it first" it saves first. The
  count stands still while you talk. **Seconds to cancel** in the settings gives you
  from 1 to 10.
- Only four things wait for your yes: money you never spoke of, what you said not
  to do, what another program asks for, and a text that hides a command. While
  the screen is locked, nothing goes by itself.
- If you want to be asked instead, say "ask me first", or turn on **Ask me before
  it sends, deletes or closes** in the settings. If you want neither, turn off
  **Count down before it sends, deletes or closes**: then it does it at once, and
  there is no time to say no.
- It stops when you touch the mouse or the keyboard, unless it works in the
  background.
- It never locks the Mac, logs you out or forces an app to quit.
- At the end it looks at the screen again. If it cannot see that it worked, it
  says so.

Text on a screen can fool an agent that reads it. Do not leave it alone with
something you would not want done.

## Benchmarks

This program, and the last version whose brain was in Python: the same tasks,
model and speech model, on one Mac. Times are medians.

| | Rust | Python |
|---|---:|---:|
| Written tasks done right | 24 of 24 | 24 of 24 |
| Spoken orders done right | 27 of 30 | 25 of 30 |
| First action of a written task | 0.97 s | 1.32 s |
| First action of a spoken order | 1.9 s | 1.8 s |
| Says it is done | 5.7 s, after a last look | 5.0 s, without one |
| Questions to you in the 24 tasks | 8 | 28 |
| App on your disk | 32 MB | 324 MB |

[BENCHMARKS.md](BENCHMARKS.md) has the rest: 14 speech engines, which Claude is
best for Live, how it was measured, and what was not.

## Command line and MCP

The app is also a command:

```sh
alias freefall=/Applications/Freefall.app/Contents/MacOS/Freefall   # where you put it
freefall doctor     # what works here, and what to fix
freefall tried      # what you asked for and looks as if it had not worked
freefall help
```

Other agents can use the app that is open, with the mode and the permissions you
gave it:

```sh
claude mcp add freefall -- /Applications/Freefall.app/Contents/MacOS/Freefall mcp
```

`freefall serve` opens the brain for a front end of your own, which talks to it
as [protocol](protocol/README.md) says. What the app does not show can be set in
`~/.config/freefall/config.toml`: every setting is in
[config](brain/kernel/src/config/mod.rs).

## Windows and Linux

There is a terminal program for [Windows](windows/README.md) and one for
[Linux](linux/README.md), with the same brain and without voice. They act in the
background, in one app that you name: on Windows with clicks, text and single
keys, on Linux through what accessibility lists. They compile, and what they
decide is tested, but **nobody has run them on a real desktop yet**.

## Development

```sh
./check.sh        # format, lints and 2,600 tests, without network or screen
```

[ARCHITECTURE.md](ARCHITECTURE.md) says what is where,
[CONTRIBUTING.md](CONTRIBUTING.md) how to change it, and
[SECURITY.md](SECURITY.md) how to report a way around the safety checks.

## Credits

- [Walid Boulanouar](https://github.com/walidboulanouar/freefall) and everybody
  who sent changes to Freefall. What it does, how it draws, its protocol and most
  of its safety rules come from there.
- aievolutionpl's
  [Voice-control-agent](https://github.com/aievolutionpl/Voice-control-agent)
  (MIT), for the keys of Windows.
- Cohere (Apache 2.0), NVIDIA and Moondream (CC BY 4.0) for the speech models,
  and melser, istupakov and Olicorne for making ONNX files of them.
- [Geist](https://github.com/vercel/geist-font) by Vercel and basement.studio
  (SIL Open Font License 1.1), for the letters.

[MIT](LICENSE), as the original.
