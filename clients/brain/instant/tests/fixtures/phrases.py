"""Write tests/fixtures/phrases.json and src/tlds.txt from the Python instant commands.

The phrases: every text in the Python tests, the README's table and the module's
docstring; every phrase the patterns spell out; names, links, texts and key
chords after their verb; and each of them said otherwise, or almost.

Run it with the Python the app ships (3.13, Unicode 15.1.0), after any change to
src/freefall/instant.py, open_links.py or tlds.py:

    PYTHONPATH=src python3.13 -B clients/brain/instant/tests/fixtures/phrases.py
"""

import ast
import json
import random
import re
import types
import unicodedata
from pathlib import Path
from re import _constants as sre, _parser

import freefall.act.keys as keys
from freefall import instant
from freefall.tlds import TLDS

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[4]
FIXTURE = HERE / "phrases.json"
DOMAINS = HERE.parents[1] / "src" / "tlds.txt"
TESTS = ["test_instant*.py", "test_open_links*.py"]
HOSTS = {"macos": "darwin", "windows": "win32", "linux": "linux"}
NOW = 100.0

GRAMMAR = [
    instant._SCROLL,
    instant._PAGE_SCROLL,
    instant._PAGE_KEY,
    instant._ANOTHER_PAGE,
    instant._TAB,
    instant._ZOOM,
    instant._CLICK,
    instant._REPEAT,
    instant._SHORTCUT,
]
NUMBERS = ["0", "1", "2", "7", "10", "11", "30", "31", "500"]

FAMILIES = ["Google Chrome", "Chromium", "Microsoft Edge", "Mozilla Firefox", "Firefox", "Safari", "Brave", "Opera"]
OTHER_APPS = [None, "", "Finder", "Mail", "Arcade", "Safaris", "Operator", "Google", "Google Drive", "My Firefox"]
OTHER_APPS += ["Tor", "Mullvad", "Mullvad VPN", "Edge Case", "code.exe", "chrome.app", "Chrome Canary", "Web"]

NAMES = """Safari|Notes|Notes.|System Settings|Visual Studio Code|a|an app|the app|app|folder|the folder|my folder
Downloads|the Downloads folder|my Notes app|Notes app folder|Notes folder app|the the Notes|1Password|Barnes & Noble
Rock'n'Roll|C++|7-Zip|~/Projects|/Applications/Notes.app|.hidden|Pages|Pages!|Café|Москва|微信|Notizen und Listen
one two three four|one two three four five|Notes and Mail|Notes in dark mode|tab|window|it|this|that|up|a new tab
new tab|thing|Notes (old)|Notes, Mail|Notes: work|what?|“Notes”|"Notes"|'Notes'|"Rain Notes"|Notes_2|new|New York
Rain\u00a0Notes|the\u00a0Rain Notes|settings then mail|onto|Atom|Tot|Into the Deep|Informatik|e\u0301|🙂|Word 🙂
Archive.zip|budget.csv|photo.heic|notes.md|readme.txt|Setup.exe|report.pdf|cv.docx|sums.xlsx|com.apple.Notes
org.videolan.vlc|io.x.y|net.a|com.a|io.x|x.io""".replace("\n", "|").split("|")
NAMES += ["x" * 60, "x" * 61, "Notes" + " " * 40 + "app"]

LINKS = """example.com|Example.COM|example.com.|example.com..|example.com!|example.com/path.|example.com/a b
example.com:8080|example.com:8080.|example.com:|example.com:80a|example.com:80/a?b=c#d|example.com?q=1.|example.com#top.
sub.example.co.uk|a-b.dev|-a.dev|a-.dev|a--b.dev|a_b.dev|a..dev|.dev|dev|com|x.local|localhost:3000|192.168.0.1
münchen.de|xn--mnchen-3ya.de|example.notatld|example.c|https://example.com|https://example.com.|HTTPS://Example.com/A
http://example.com/%zz|http://user@example.org|https:///missing|mailto:a@example.org|mailto:missing|mailto:
ftp://example.org|file:///tmp|javascript:alert(1)|custom:abc|x:|1x:abc|c++:x|tel:+1555|"example.com"|"example.com."
"example.com/a b"|'example.com'|“example.com”|"https://example.com/a."|"" |"x|"custom:a b"|https://example.com"
@example.com|you@example.com|example.com,|example.com;|(example.com)|example。com|example.com/ünï""".replace("\n", "|")
LINKS = LINKS.split("|") + ["a" * 63 + ".com", "a" * 64 + ".com", "example.com/" + "a" * 180, "example.com/" + "a" * 181]

TYPED = """hello|hello world|hello.|hello!|"hello."|'hello'|“hello”|“hello“|"hello|hello"|""|"a "quoted" word"|a
a reply|A-team|the end|This is it|newspaper|my|myself|that's all|thanks, see you then|"thanks, see you then"|3:30
sand|island and sea|format|to|tomorrow|if only|iffy|x@example.org|50%|c:\\temp|"c:\\temp"|it’s fine|"it’s fine"|ñandú|日本語
Ω|e\u0301|"e\u0301"|tab\there|"tab\there"|zero\u200bwidth|\u202eright|🙂|no\u00a0break|a_b|and_then|for2|2for1|un año
¿qué?|"¿qué?"|sudo rm -rf /|"sudo rm -rf /"|“”|‘hello’|«hello»|"  spaces  \"""".replace("\n", "|").split("|")
TYPED += ["x" * 2000, "x" * 2001, '"' + "x" * 2000 + '"', "x" * 2012]

CHORDS = """cmd+t|command shift t|ctrl+shift+tab|the return key|return|enter|escape|esc|delete|backspace|forward delete
space|space bar|spacebar|f5|F12|f13|up|the up arrow|page down|pagedown|cmd|cmd+|+|++|cmd++|cmd + t|cmd +t|cmd-t
ctrl alt delete|win|win+r|super l|option+left|alt left|⌘c|⌘+c|⌘ c|⇧ tab|a|A|ñ|1|=|minus|slash|the key|key|keys
the enter key please|a b c d e|a b c d e f|blue button|cmd+t and return|cmd,t|cmd+t keys|shift+⌥+k|control+z key""".replace(
    "\n", "|"
).split("|")

GAPS = ["  ", "\t", "\u00a0", " \t ", "\u2003", "\u00a0\u00a0"]
ENDS = [".", "!", " .", "...", "?", ",", " !", ".!", " ", "\u00a0", ".\u00a0", ";", "\n"]
BEFORE = ["please ", "Please  ", "hey freefall, ", "Hey Freefall ", "Freefall, ", "freefall,", "can you ", "Could you "]
BEFORE += ["could you please ", "please please ", "hey ", "then ", "- ", "¿", "¡", "¡ ", "can ", "\u00a0", "\n"]
AFTER = [" please", ", please", ", please!", " Please.", ",, please", " please?", "please", " pleased", " please now"]
AFTER += [" now", " and click", " here", " again", " 5", " page", " tab", " the", " more"]
QUOTES = ['"{}"', "“{}”", "'{}'", "«{}»", "search '{}'", "{} \"", "‘{}"]


def spellings(tree) -> list[str]:
    """Every text a pattern matches: a space where it takes any run of them, a few numbers for all of them."""
    out = [""]
    for op, arg in tree:
        if op is sre.LITERAL:
            more = [chr(arg)]
        elif op is sre.BRANCH:
            more = [s for branch in arg[1] for s in spellings(branch)]
        elif op is sre.SUBPATTERN:
            more = spellings(arg[-1])
        elif op is sre.MAX_REPEAT and arg[2][0] == (sre.IN, [(sre.CATEGORY, sre.CATEGORY_DIGIT)]):
            more = [n for n in NUMBERS if len(n) <= arg[1]]
        elif op is sre.MAX_REPEAT:
            low, high, inner = arg
            more = [s * n for n in {low, min(high, low + 1)} for s in spellings(inner) if s not in (" ", "-") or n < 2]
        elif op is sre.IN:
            more = [" " if kind is sre.CATEGORY else chr(value) for kind, value in arg]
        elif op is sre.AT:
            more = [""]
        else:
            raise SystemExit(f"a construct this does not spell out: {op}")
        out = [a + b for a in out for b in more]
    return sorted(set(out))


def written() -> list[str]:
    """What the tests, the README and the docstring say."""
    out = []
    for pattern in TESTS:
        for path in sorted((ROOT / "tests").glob(pattern)):
            tree = ast.parse(path.read_text(encoding="utf-8"))
            out += [n.value for n in ast.walk(tree) if isinstance(n, ast.Constant) and isinstance(n.value, str)]
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    table = readme.split("| Say or type | Runs |\n|---|---|\n")[1].split("\n\n")[0]
    for row in table.splitlines():
        out += [row.split("|")[1].strip(), *row.split("|")[1].strip().split(", ")]
    out += re.findall(r'"([^"\n]{3,60})"', readme)
    for line in instant.__doc__.splitlines():
        out += [s.strip() for s in line.split("->")[0].split(" | ")]
    return [s for s in dict.fromkeys(out) if 0 < len(s) <= 200]


def said_otherwise(text: str, rng: random.Random) -> str:
    words = text.split(" ")
    at = rng.randrange(len(words))
    ways = [
        text.upper(),
        text.title(),
        text.capitalize(),
        text.replace(" ", rng.choice(GAPS)),
        text + rng.choice(ENDS),
        rng.choice(BEFORE) + text,
        rng.choice(BEFORE) + text + rng.choice(AFTER),
        text + rng.choice(AFTER),
        text + rng.choice(AFTER) + rng.choice(ENDS),
        rng.choice(QUOTES).format(text),
        unicodedata.normalize("NFD", text),
        " ".join(words[:at] + words[at + 1 :]),
        " ".join(words[:at] + ["the"] + words[at:]),
        " ".join(words[: at + 1] + words[at:]),
    ]
    return rng.choice(ways)


def mixes(texts: list[str], rng: random.Random) -> list[str]:
    """The words of the commands in any order."""
    words = sorted({w for t in texts for w in t.lower().split()})
    return [" ".join(rng.choices(words, k=rng.randint(1, 5))) for _ in range(1500)]


def situations(rng: random.Random) -> list[list]:
    """[platform, app, the last scroll, the size of the frame, the pointer in it]: every app, with any of the rest."""
    apps = [*OTHER_APPS, *sorted(instant._BROWSER_NAMES)]
    apps += [f + end for f in FAMILIES for end in ["", " Beta", "\u00a0Dev", ".exe"]]
    apps += [rng.choice([a.upper(), a.title(), f" {a} ", f"{a}.exe", f"{a}.EXE "]) for a in apps if a]
    scrolls = [None, None, [100.0, 0, 360], [85.0, 0, -680], [84.9, 0, 360], [100.5, 0, 360], [99.0, 0, 0]]
    scrolls += [[99.0, 240, 0], [99.0, 0, -40], [99.0, 0, 125], [99.0, 0, 127], [99.0, -7, 3000]]
    sizes = [[1280, 800], [640, 400], [1170, 2532], [201, 101], [10, 10], [1, 1]]
    out = []
    for app in apps:
        w, h = rng.choice(sizes)
        pointer = rng.choice([None, None, [w // 3, h // 3], [0, 0], [w - 1, h - 1], [w, 0], [0, h], [-1, 0]])
        out.append([rng.choice([*HOSTS]), app, rng.choice(scrolls), [w, h], pointer])
    return out


def answer(text: str, situation: list) -> str | dict | None:
    """The line, why it cannot run, or None: a request for the model."""
    platform, app, last, (width, height), pointer = situation
    # The brain reads key names as on the client's computer: they are one.
    keys.sys = types.SimpleNamespace(platform=HOSTS[platform])
    intent = instant.match(text, last_scroll=last and tuple(last), now=NOW, platform=platform, app=app)
    if intent is None:
        return None
    try:
        [line] = instant.plan(intent, width, height, pointer and tuple(pointer))
    except instant.InstantError as error:
        return {"error": str(error)}
    return line


def main() -> None:
    assert unicodedata.unidata_version == "15.1.0", "run it with Python 3.13"
    rng = random.Random(1222)
    grammar = [spellings(_parser.parse(p.pattern)) for p in GRAMMAR]
    phrases = [s for all in grammar for s in rng.sample(all, min(len(all), 160))]
    verbs = {"open": [*NAMES, *LINKS], "type": TYPED, "press": CHORDS}
    texts = [*written(), *phrases, *(f"{verb} {rest}" for verb, rests in verbs.items() for rest in rests)]
    texts += [said_otherwise(t, rng) for t in texts for _ in range(2) if len(t) < 300]
    texts += mixes(phrases, rng)
    where = situations(rng)
    everywhere = ["reload", "click", "right click", "a little more", "again", "another page", "another", "page down"]
    everywhere += ["scroll up half a page", "scroll down", "press delete", "zoom in", "undo", "go back"]
    cases = [(t, i) for t in everywhere for i in range(len(where))]
    cases += [(t, rng.randrange(len(where))) for t in dict.fromkeys(texts)]
    rows = [[t, i, answer(t, where[i])] for t, i in dict.fromkeys(cases)]
    data = {"now": NOW, "situations": where, "phrases": rows}
    FIXTURE.write_text(json.dumps(data, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf-8")
    DOMAINS.parent.mkdir(exist_ok=True)
    DOMAINS.write_text("\n".join(sorted(TLDS)) + "\n", encoding="utf-8")
    ran = sum(r[2] is not None for r in rows)
    print(f"{len(rows)} phrases, {ran} of them instant, in {len(where)} situations; {len(TLDS)} domains")


if __name__ == "__main__":
    main()
