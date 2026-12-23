# How Freefall is built

One Rust workspace, and one program for each system. The brain is a library in
every one of them: there is nothing else to start, and no port to open.

```
 mac/program        windows, linux        brain/cli: `freefall serve`
      |                   |                          |
   mac/app             console            a front end of somebody else
      |                   |                          |
      +---- two channels -+------- or a WebSocket ---+
                          |
             the messages of `protocol`
                          |
                        brain
```

An app sees, acts and talks with the user. The brain hears, thinks, decides what
may run, and checks what came of it.

## What happens with a request

1. The app sends what the user wrote, or their voice while they hold the key.
   `speech` makes text of it. The names in it are known by then: the user's own
   words, their apps, and the tabs and windows that are open, which the app reads
   in the moment they begin to talk. They are in memory only (`Config::open`).
2. "Next song", "turn it down a bit" and other words that say it all need no
   model, in English or Spanish: `instant` makes lines of them. "Go to Invoices"
   is one of them while something is called so.
3. In Live, and for what is asked in Drive, `live` lets Claude Code write the
   whole way at once, a line for each step: `open "Notes"`, `press cmd+n`,
   `type "Laura"`. What is not on the screen yet goes by its words, as in
   `click @"New note"`, and is looked for once the screen stands still. What was
   in the picture is taken for it only when it is called so: in a menu that did
   not open, "Edit" is no chat with that word in it. Claude sees the screen again
   only where the next step depends on it. The app or the tab that the request
   begins with ("open Notes and ...", "go to Invoices and ...") comes up while
   Claude reads the rest.
   A pause does not end a request. Until something came of it, what the user says
   next is a part of it: Claude is asked again, with all the words as one request.
   A longer one has a list of its parts, which is open until all of them are
   crossed off. What the user adds joins it, marked by Claude with a +, and the app
   shows that it waits. Nothing is done while a part is left: Claude hears which,
   once, and goes on or asks the user. A line that waits for their yes goes on
   waiting when the word that was heard is no answer.
   After an order that was about a screen that kept still, Claude gets the next
   picture when the user begins to talk, and the words alone when they are there.
   Without internet it is asked once that is back, with all they said until then.
   A reply that does not begin within two seconds is asked for once more, and after
   six seconds the user reads that Claude is slow: what needs no thinking does not
   wait for it. One process of Claude Code takes 24 turns; the next one starts
   before that, so nobody waits for it.
4. A long job that Live hands over goes the same way, beside the conversation.
   Other models and other modes are for `planner`. Before each step it shows the
   model the newest picture and a list of what can be pressed in it. When the
   model says `done`, another question with a new picture finds out whether it
   worked.
5. `gate` lets a line pass, announces it, asks the user or refuses it. Nothing
   runs around it. What the user asked for in their own words passes. What else
   sends, deletes or closes is announced, and runs unless they stop it. When a
   field says that its message is for somebody whom nobody named, and Claude has
   not seen that their chat is open, nothing is written there: it looks first.
6. The app does it and says what came of it. A window of its own that is in the
   way, such as the settings, steps aside first: no picture shows it. A line is
   done when the app shows what it was for: a text is in its field, the field is
   empty after it was sent, the tab is gone after cmd+w, what an app asked is gone
   after a "cancel", a dragged tab is where it was dropped.
   Else it has failed and says why (`not_done` in `protocol`), the model looks
   again, and nobody is told that it is done.

## Crates

A crate uses only those below it.

| `brain/` | One job |
|---|---|
| `cli` | The command `freefall`, and the only place that picks who thinks, judges and hears |
| `server` | A session with an app: one task at a time, whoever asked for it |
| `realtime` | A conversation with a service that hears, sees and speaks: Gemini, OpenAI, Qwen |
| `live` | Claude Code, kept running, writes the whole way to what the user wants: in Live, and for one request |
| `data` | The files of the user: notes about apps, logs, the record of what they asked for and what in it did not work, the tokens of today and what they would cost, their voice if they want it recorded |
| `planner` | A task, from what the user asked to what happened |
| `instant` | The phrases that need no model |
| `models` | Who thinks: Claude Code, Codex, services with a key, servers of the user |
| `decide` | Who judges besides the words of the gate: a model or a service |
| `speech` | From sound to words, on this computer or with a service |
| `gate` | Allow, ask or deny a line. One agent acts at a time, and a picture shows only what it may |
| `http` | The one HTTP client: limits, streams, errors without secrets |
| `kernel` | What everybody shares: settings, the clock, private files, what must not be shown, what a request costs, and the traits a part asks for |
| `lines` | The lines a model writes, the names of keys, the list of elements |
| `picture` | Pictures of a screen: made, cut, compared, encoded |
| `text` | What is a letter, a space or the same letter, for whatever must be safe, and the language somebody talks in |

| `mac/` | One job |
|---|---|
| `program` | The app for the menu bar, and the only place that knows all the others |
| `ui` | The menu, the settings, the history, the first steps, the shortcuts |
| `app` | The session with the brain and the state of the app, without windows |
| `stage` | The companion, its question, and what the agent draws over the screen |
| `eyes` | Pictures that may leave the Mac, and the elements in them |
| `hands` | Does a line: mouse, keys, accessibility, links, the clipboard |
| `voice` | The microphone and who else uses one, the voice, permissions |
| `update` | A newer version of the app: found on GitHub, fetched, checked, put in place |
| `system` | Apps, windows, screens and what accessibility says of them |

| | One job |
|---|---|
| `console` | What the programs for a terminal share: what the user types, their consent, the session, what is private, what is safe |
| `windows`, `linux` | What only that system has: pictures, elements, mouse and keys |
| `protocol` | What an app and the brain say to each other, checked against its [schema](protocol/README.md) |

## Rules

**A part asks for a trait** (`Model`, `Decider`, `Recognizer`, `Hands`, `Desk`)
and gets it through its constructor. Only `brain/cli` and `mac/program` name the
real ones. Tests give them stand-ins, which every crate offers in `testing`.

**One reason to change.** A module does one thing and says so in its first line.
If that sentence needs an "and", it is two modules.

**What decides is pure**: values in, values out, no clock, no system. What
touches the system decides nothing and is thin, because no test sees it.

**Said once.** A rule, a sentence to the user and a name have one place.

**Only what is used.** A setting, a branch or an event nobody needs goes.

**Only a program has a version**, and hands it to whoever shows or tells it. So a
new one builds the programs again and nothing below them.

**Comments say why.** A rule that is there because something went wrong keeps
that reason in a line. Names, comments and messages are in English; words that
users say or buttons show may be in any language.

**Errors are values.** `unwrap` and `expect` only where the code above proves it.

## Threads

The brain and the session of an app run on one thread, with tokio: their state is
`Rc`, `Cell` and `RefCell`, and no borrow is held over an `.await`. Dropping a
future stops its work. What takes more than a few milliseconds, such as a speech
model or an image, goes to `kernel::job::off_thread`.

On the Mac there are more:

- **Main**: AppKit, and nothing that waits.
- **Hands**: one line at a time. The thread that listens to the user's mouse and
  keyboard can stop it between two events.
- **Eyes**: the queue of ScreenCaptureKit, and a thread for accessibility, which
  an app that hangs answers late.
- **Sound**: Core Audio's own threads only pass sound through a ring.

The engine publishes what there is to see as a value and the main thread paints
it. What the user does goes back as a value. Neither calls the other.

## What every program keeps

Private:

- No picture leaves before the user agreed to everybody who gets it.
- With one app chosen, the session is bound to that process, by its number and
  the moment it started. Everything else in a picture is black before it is
  encoded, and nothing else is read or pressed. When the app is gone, so is the
  session.
- A password field is black and never read, nor anything in it. When some
  program takes a password and nobody says where, there is no picture. Escape,
  another app and another tab work then, too: nobody is locked in.

Safe:

- A dry run and Guide post nothing, whatever the brain sends: the hands refuse.
- A question that nobody answers is a no. A program that cannot ask says no, and
  tells the user. Silence is a yes only to what is announced, and any words but a
  yes stop that. Only an app that can count down hears of it.
- Only what the user said or wrote counts as asked for: never the words of a
  page, of a model or of another program.
- Esc twice stops everything, and whatever the agent held is let go.
- "Cancel" stops everything, too, and then a line of its own says no to what the
  app in front asks. No model is told of that line. It posts an Escape only where
  a question surely takes every key: in a terminal that would stop what runs
  there.
- Locking the computer, logging out and forcing an app to quit are never typed.
- What the agent posts is marked, and nothing marked can answer its questions.

## Dependencies

Pinned exactly in `Cargo.toml`, with their checksums in `Cargo.lock`, and with a
license that `deny.toml` allows. A new one needs a reason. There are no SDKs of
vendors: a request is a URL, headers and JSON.
