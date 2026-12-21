"""A long `say` is also put on the answer card (server/dispatch.py, local
change): the bubble shows four short lines for a few seconds, the card grows,
scrolls and stays until dismissed. Scripted planner, a Mac client played by
the test, no model calls."""

import asyncio

from freefall.providers.fake import FakeProvider

from brain_host import as_brain_host
from test_draw import answer_all, client
from test_server import send, until

LONG = "La ventana se llama Preferences. " + "Tiene cuatro casillas y dos botones abajo a la derecha. " * 3


def run_task(monkeypatch, script, n, **kw):
    as_brain_host(monkeypatch, "macos")
    planner = FakeProvider(script=[script])
    monkeypatch.setattr("freefall.server.session.get_provider", lambda *_: planner)

    async def run():
        async with client(**kw) as (ws, s):
            await send(ws, "input.text.append", text="what is in this window")
            lines = await answer_all(ws, n)
            await until(ws, "task.updated", state="done")
            return lines

    return asyncio.run(run())


def test_a_long_say_is_also_shown_on_the_answer_card(monkeypatch):
    lines = run_task(monkeypatch, f'say "{LONG.strip()}"\ndone "told"\n', 3, mode="dry-run")
    assert lines[0].startswith('say "La ventana se llama Preferences.')
    assert lines[1] == f'answer "{LONG.strip()}"'  # the same words, whole
    assert lines[2] == 'done "told"'


def test_a_short_say_stays_on_the_bubble(monkeypatch):
    lines = run_task(monkeypatch, 'say "Hecho."\ndone "told"\n', 2, mode="dry-run")
    assert lines == ['say "Hecho."', 'done "told"']


def test_a_client_that_does_not_draw_gets_no_card(monkeypatch):
    lines = run_task(
        monkeypatch, f'say "{LONG.strip()}"\ndone "told"\n', 2, mode="dry-run", capabilities=("ax.query",), target=None
    )
    assert lines[0].startswith('say "') and lines[1] == 'done "told"'
