# Security

Freefall sees your screen and can use your apps. Treat it like somebody who sits
at your computer.

## Tell us about a hole

Report it privately: on GitHub, **Security > Report a vulnerability**. Please do
not open an issue for it.

What counts, above all:

- a line that acts although the mode, the gate or the user said no
- a picture, a text or a sound that leaves although nobody agreed to it, or that
  shows a password field or an app that was not shared
- a key or a token in a log, an error or a file that others can read
- a page, a file or another program that makes the brain do something

## What it relies on

- **Your account.** A program that runs as you can read what Freefall reads.
  `freefall mcp` comes in through a socket that only you can open. `freefall
  serve` takes whoever connects from this computer, and no page of a browser:
  start it only while you use it.
- **What apps say of themselves.** A password field is known because its app calls
  it one. A field that an app draws by itself, without telling the system, looks
  like any other. Share one app instead of the screen when that matters. While
  no app says which field has the keyboard, Return runs without a question, and
  it may send what is there.
- **The gate.** What is risky is found by rules on the words and by a judge, and
  neither is perfect. A page can hold words that are meant to fool the model.
- **Your words.** What you asked for runs without a question. That is read from
  what you said or wrote and never from the screen, but it is about the kind of
  thing: after "send it to Ana", a step that sends something else does not ask
  either. Payments always ask. With Live on, whoever the microphone hears can
  ask for something.
- **The key of the author.** The app updates itself from the releases of this
  repository, over https and from nowhere else. Before anything of a newer
  version runs, macOS checks that it is whole and signed with the certificate of
  the app that runs. That key is on the Mac of the author and not on GitHub: who
  gets into the account can publish a release, and no app takes it. An app that
  you built yourself has another signature, and stays as you built it.

[README.md](README.md) says what leaves the computer and what it asks first.
