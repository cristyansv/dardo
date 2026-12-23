# Freefall for Linux

One program, for the terminal, on X11 and on Wayland. The brain is part of
it: nothing else has to run, and it opens no port.

```
freefall                                      # asks you what to do, time after time
freefall --text "find the invoice of March"   # does that and ends
freefall --mode background --private gedit --text "write down the date"
freefall --help
```

As it starts, Freefall only tells what it would do. `--mode background` lets
it act, in the one app `--private` names, without your mouse; `--mode guide`
explains. `--fake` tries it on a screen that is none, on any system.

Whoever names no model gets the first that works: a key in the environment,
the Claude or ChatGPT plan of a Claude Code or Codex CLI that is signed in, or
Ollama. Before the first picture Freefall says who gets to see what, and asks
for your yes, once per service (kept in `~/.freefall`). Esc twice stops
everything on X11. On Wayland no program sees your keys, so your desktop asks
you to confirm a shortcut for that (Super+Esc, if you leave it). GNOME only
does so for an app that it knows: put the program on your PATH as `freefall`,
and `packaging/ai.freefall.app.desktop` into `~/.local/share/applications`.

In the background it uses the elements that accessibility lists, and nothing
else: it presses them and writes into them. No key, no click on a place and no
scrolling reaches the app, so what is not in the list it leaves to you. It
opens no app and finds no tab by its name, as the app for the Mac does. And
what you did not ask for, such as to send or delete something, it does not do:
a terminal has no way to ask you. It says what it left.

`--private` takes the name of the program, of its X11 class or of its AT-SPI
application; with two of them running it wants `pid:NUMBER`. On Wayland the
desktop asks you for the window, and does not say whose it is: what you pick
there is what Freefall sees.

A model on a small GPU can take a minute to read a large picture.
`--max-width 1280` makes the longest side that long, and it answers sooner.

## What it does with Linux

What decides is plain Rust and tested on any system; `desktop.rs` picks the
parts that call Linux.

| Part | X11 | Wayland |
|---|---|---|
| Pictures of a display | the root window, monitors from RandR | ScreenCast portal and PipeWire, with the feature `pipewire` |
| Pictures of one app | the pixmaps of its windows (Composite), put on black. A window counts once Damage says that the app has drawn all of it since its pixmap was made; until then it could show what another window left there. With a compositor it counts at once: no other window ever was in its pixmap | the one window you pick in the portal |
| Elements | AT-SPI, only with `--private`, and only of connections of that process, checked again for every name met on the way. What a password field holds is never read, and of GTK 4 no field at all: it does not say that its text is hidden. Nor does it say where its windows are, so with several of them the places are off | the same |
| Hands, background | the actions of AT-SPI (one that means press, never just the first) and its text. Focus, points and keys are refused: the pointer never moves | the same |
| Hands, drive | XTest | RemoteDesktop portal |
| The user | raw events of XInput2 | GlobalShortcuts portal, and only a shortcut the desktop says it bound |

Which process a window belongs to is told by its number and the moment it was
made. A mode that acts does not start without a way to stop it, and Freefall
ends when that is gone. Drive mode, with your mouse and keyboard, is written
but not offered: nobody has seen it on a real desktop, and in a terminal you
have no way to answer when the agent asks.

From PipeWire it takes 32-bit pictures in shared memory or in linear DMA
buffers, and only from the stream the portal named. If the desktop offers
something else it says so instead of looking elsewhere, such as at a camera.

## Tests

`cargo test -p freefall-linux` runs what decides, on any system.

`scripts/e2e.sh` runs the rest on a Linux machine: a virtual X server,
AT-SPI and two small GTK windows, one of the app Freefall may see and one of
another that lies on it. It checks that nothing of the other one is ever seen,
that elements are used without the pointer, that no password is in the list,
and that the whole program fills in a form with a scripted model. **It has not
run since the brain became part of the program**: so far that was only
type-checked from a Mac, the Wayland part against the headers of PipeWire
1.4. The portals of Wayland have never been tried on a real desktop.

## The AppImage

```
linux/packaging/build-appimage.sh [--no-pipewire]
```

builds `Freefall-x86_64.AppImage`: the program and a short script that says
what to install when PipeWire's library is missing, which has to be the one of
your system. The tools it downloads are pinned and checked, and it fails if
the program holds a path of the machine that built it. It publishes nothing,
and has not run since the brain became part of the program either.
