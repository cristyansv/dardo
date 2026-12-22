# What is different from the original

For whoever comes from
[Freefall 0.3.0](https://github.com/walidboulanouar/freefall). What is not here
is meant to be the same. The last version with the Python and the Swift code is
the tag `python-and-swift`.

## New

- **Live with a Claude plan.** You talk, a speech model on your computer writes it
  down, and Claude Code answers and acts. No key, no Gemini.
- **Better hearing.** Cohere Transcribe Nano and Parakeet Ultra run on your
  computer, besides Parakeet v3.
- **A last look that can say "I do not know".** The question is whether a task
  worked, did not, or cannot be seen. The original asked yes or no, and took what
  leaves no trace for undone.
- **Long answers** can be read whole, copied and inserted.
- **One program.** No Python, no second process, no port. Leaving the app leaves
  nothing behind.

## Gone

- The installer and the feed of versions. The app looks for its own releases.
- `freefall run`, `replay` and `bench`: the brain has no eyes and hands of its own
  any more. The apps have them.
- MCP over HTTP. `dardo mcp` talks over standard input and output.
- Saved routines and the pointer models: they were experiments.
- Whisper and Canary through ONNX: slower or less precise than what stays.
  Whisper runs through whisper.cpp (`whisper-local`).
- In the Mac app: where the brain is and its logs, signing in to ChatGPT, the
  practice with a script, OpenAI's voice for the answers.
- Drive mode on Windows and Linux, until somebody has seen it on a real desktop.

## Changed

- **The name**, and with it those of the program, its files and its variables:
  `dardo`, `~/.config/dardo/`, `DARDO_*`.
- **What you ask for is no question.** "Send it" sends it, "delete the draft"
  deletes it. The original asked each time.
- **What you did not ask for is no question either.** It is shown, 3, 2, 1, and
  happens unless you say anything but "yes" or press Esc. Only money you never
  spoke of and what you said not to do wait for a yes, and everything does once
  you turn that on. In the original no answer was a no.
- **Fewer questions.** Writing into a field of its own window does not ask because
  of what the field is called. Sending what is in it does. A line does not ask
  either because nobody knows which field has the keyboard, as is so right after
  every click and shortcut.
- **A step waits for the screen**, not for a fixed time.
- **Settings.** The app keeps its own in one JSON file, and does not read those of
  the original. `config.toml` has the form it had; it is now
  in `~/.config/dardo/`. A setting that
  does not exist, or not any more, is told and does nothing.
- **A key alone changes nothing** in a terminal: only the services that you named
  get something. The app names them all and asks.
- **Options** are written in full, and one that does not exist is an error.
- **The end of a task** says so when nobody could see whether it worked.
- **The protocol** has the messages that are used. A `client.state` replaces the
  one before.
