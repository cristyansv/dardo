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
  thing: after "send it to Ana", a step that sends something else runs too. With
  Live on, whoever the microphone hears can ask for something, but not while you
  are on a call on this Mac.
- **Whoever talks.** With Live on, everything that the microphone hears goes to
  Claude as words, and a picture of the screen can go along with them or ahead of
  them, when somebody begins to talk. Half a second after another app begins to use
  a microphone, as on a call, it hears nothing more until that is over, unless you
  tell it to with Control twice. What macOS hears by itself, as for "Hey Siri", does
  not count. It knows nothing of a call on a phone beside your Mac: mute it for that.
- **Your silence.** What you did not ask for is on the screen for three seconds, or
  as many as you chose in the settings, and then it happens, unless you say anything
  but a yes or thanks. With the countdown turned off it happens at once. Who does not
  look does not see it, and while the screen is locked nobody can: then it waits
  for a yes. Money you never spoke of waits for a yes, and so do what
  another program asks for and a text that hides a command: letters spelled in
  escape codes, or a line that starts another agent. For everything else there is a
  switch in the settings, "Ask me before it sends, deletes or closes": use it when
  you leave the agent alone, or with pages you do not trust.
- **The names of your tabs.** When you begin to talk, Freefall reads the names of
  the tabs and windows that are open, so that it hears "go to Invoices" right and
  can go there. They stay in the memory of your Mac until the next time. Only when
  none has the name you said does your model get them, to find the one you mean: at
  most 40, and also of those that no picture shows, as in a private window behind
  another. No log of Freefall keeps that list, and with one app shared it is that
  app's alone.
- **What you ask, if you want a record.** "Keep what I ask and what came of it, for
  14 days" in the settings is off until you turn it on. Then
  `~/.freefall/record.jsonl` has your words, as they were understood: that is the
  point of it. It never has what Freefall typed, pictures, what is in your files, or
  keys. The words of an order are only counted when you speak of a password, a key
  or a code in it, or when something of it was typed into a password field. A
  password that you say for anything else, without calling it one, is in it. When a
  model gives up, its reason is there in its own words, which can be about what was
  on your screen. Only you can read the file, and so can a program that runs as you.
- **Your recordings.** "Record my voice, for 7 days" in the settings is off until
  you turn it on. Then the sound of what you say lies on your disk, with the words
  that were understood: also a password that you say aloud, and what others say near
  you, so tell them. It is in `~/Library/Application Support/Freefall/voice`. Other
  people with an account on this Mac cannot open it, but every program that runs as
  you can. Freefall sends nothing of it anywhere, and the menu says that it is on.
  Each phrase goes after 7 days, and "Delete" takes all of them at once. A backup of
  your Mac, such as Time Machine, can hold them for longer.
- **The key of the author.** The app updates itself from the releases of this
  repository, and nothing of a newer version runs before macOS found it whole and
  signed by whoever signed the app that is there. That key is not on GitHub:
  whoever gets into the account can publish a release, and no app takes it.

[README.md](README.md) says what leaves the computer and what it asks first.
