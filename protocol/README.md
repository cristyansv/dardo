# What the brain and an app say to each other

[freefall-protocol.v1.json](freefall-protocol.v1.json) is the contract, as JSON
Schema (draft 2020-12) with an example of every message. This page is for whoever
builds an app of their own: start `freefall serve`, and connect to
`ws://127.0.0.1:8765/v1/session`.

One connection is one session. A text message is an envelope:

```json
{"type": "input.text.append", "data": {"text": "open the invoice"}}
```

A binary message is a picture or sound: 13 bytes of header (`>BdI`: the kind, the
time, a number) and then a JPEG (kind 1) or 16-bit PCM at 24 kHz, mono (kind 2
from the microphone, kind 3 from the brain).

## A session

| The app | The brain |
|---|---|
| `session.create`: the mode, what it can do, its system | `session.created` |
| A picture, and then `media.frame.meta` with its number, its display and its place on it. Another one whenever the screen has changed | |
| `ax.elements`: what can be pressed in that picture, numbered | |
| `input.text.append`: what the user wants. Or their voice, and `input.audio.end` | `computer.label.updated`, `task.updated` |
| | `computer.commands`: one line to do, such as `click 640 360` |
| `computer.command.results`: whether it worked, and when. The brain waits 30 s for it | the next line, until `task.updated` says `done` or `stopped` |

Every line reaches the app, also those that do nothing, such as `say` and `done`.
Coordinates are pixels of the picture that `frame_seq` names. A dry run gets the
same lines, and only shows them.

When it asks something (`confirm.request`), show its `summary` as it is: it says
what will happen, in the language the user talks in. Then answer `confirm.reply`:
a no when they said nothing for `countdown_s` seconds, which stand still while
they talk.
The user can also answer out loud: then the label is no longer `Waiting for
you`, and the question is over. When the user takes over, send
`computer.input.nack`: the task stops.

For a request with several parts the brain sends a list of them (`plan.updated`),
and sends it again each time one more is done or something was added. Show it
while the agent works, and for a while when it leaves off with a part undone: that
may wait for the user's word. An empty list takes it away. An app that has no place
for it leaves it out.
What the user asked for while the agent was at something else is `added`: show that it
waits. A shorter request has no list until then, so those parts are all there is to
show of it.

When something that the user asked for did not work, the `error` that ends it has
a list, `tried`: what the agent did for it, each with what came of it. Show its
`message` and that list until the user has read them.

An app that can count down says `countdown` in its `capabilities`. When neither it
nor the settings of the brain want `confirmations`, most requests then come with
`by_itself`: show what is about to happen and how to stop it, wait a few seconds,
longer while somebody talks, and answer yes unless they stopped it. While the
screen is locked nobody sees that: then ask as for the others. An app whose user
wants no countdown answers yes at once, and says `ultra_fast` in `session.create`:
then an order that does no harm runs as soon as its words are there.

An app that can tell what is under a point or what has the keyboard says so in
`capabilities` (`ax.at`, `ax.focus`). The brain asks it with `ax.query` before a
click, a Return or a text, and judges the line by what it hears. It types
nothing where the app says that no text would take it (`takes_text`).

One that can tell which app a name opens says `ax.app`. The brain asks it when a
request begins with opening one, and opens it while a model still reads the rest.

One that can say no to what another app asks says `cancel`. When the user says that
word, everything stops, and then comes one more line: `cancel` for a question with
nothing to write in it, `cancel any` for whatever is asked. It is for a sheet, a
dialog or a menu of the app in front. The app presses the button for it, or Escape
when there is none, and no Escape where nothing is asked: that stops what runs in a
terminal. With nothing to cancel the answer is `nothing_to_cancel`, and nobody is
told of it.

An app that shows how much the models read and write says `tokens` in its
`capabilities`. It hears the sum of the day in `tokens.today`, at the start and
each time it grows, and what that would cost at the prices of the API. While
`unpriced` is more than zero it would cost more: the brain does not know the
prices of every model.

An app that shows what its user asked for says `orders` in its `capabilities`.
Each time that something they asked for in its session is over, it hears of it in
`order.ended`: their words, what was done for it line by line, how it ended and
why. A text that was typed is only counted, and so are words that may have a
password in them. Two kinds of them are not worth a place on the screen: what was
said to somebody else (`silent`), and what they said more of before anything was
done for it (`went on`, with an empty `did`), because the next one has the words of
both.

A line that `sends` is a Return or a click that sends what is written. An app that
can read the field looks whether the text has left it, for 0.7 s at most, and
answers `still_there` when it has not. Then nobody is told that it was sent, and
the model looks at the screen.

A program in a terminal may keep what it is sent until it has time, as Claude Code
does while it answers or compacts its conversation. An app that sees a line send
what is in the box of such a program says `unread` in `observed`. The line has
gone well, and the next one runs. But before anybody is told that it was sent, the
brain asks with `ax.query` (`unread`) what became of it. While it compacts, no key
hurries what waits: the app presses none for that, and answers `compacting`.

No picture shows the windows of the app itself, and a model takes what lies under
them to be in front. In `drive` such a window goes behind the others before a line
types there or clicks on it, and the app says `stepped_aside` in `observed`. When
nothing comes to the front in its place, the line has not run, and the answer is
`target_not_front`. A chord that closes or quits goes to what is really in front.

In `background` nothing comes to the front, also what `open` and `tab` are about.
The app says `stayed_behind` in `observed` then, so that the brain does not open it
again and the user hears why they do not see it.

## What an app has to keep

- It does nothing in `dry-run` and `guide`, whatever the brain sends.
- No picture leaves before the user agreed to who gets it. With one app chosen,
  a picture shows only its windows, and when there is none there is no picture.
- It never reads what a password field holds, and never lists it.
- Esc twice lets go of everything and sends a nack with the scope `escape`.
- When it cannot ask the user, the answer is no.
- `drive` needs the user's consent in the app (`drive_consent`), and
  `drive_allowed = true` in the settings of the brain.

## A change

The schema comes first, with an example. `cargo test -p freefall-protocol` checks
every type of [src](src) against it, both ways. A new optional field is still v1.
Another meaning of one that is there is not.
