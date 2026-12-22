"""Write tests/fixtures/words.json and src/scripts.rs from the Python word check.

Run it with the Python the app ships (3.13, Unicode 15.1.0), after any change to
src/freefall/decide/local.py or to the field names in src/freefall/safety/gate.py:

    PYTHONPATH=src python3.13 -B clients/brain/gate/tests/fixtures/words.py
"""

import ast
import json
import random
import re
import unicodedata
from pathlib import Path

from re import _constants as sre, _parser

from freefall.decide import local
from freefall.safety import gate

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[4]
SCRIPTS = HERE.parents[1] / "src" / "scripts.rs"
FIXTURE = HERE / "words.json"
LETTERS = [cp for cp in range(0x110000) if not 0xD800 <= cp < 0xE000 and chr(cp).isalpha()]
# The tests of the word check, the floor and the fast path.
TESTS = ["test_risk_word*.py", "test_local_*.py", "test_gate_f*.py", "test_gate_round*.py", "test_gate_typed*.py"]


def one(pattern: str, head: str, tail: str) -> str:
    assert pattern.startswith(head) and pattern.endswith(tail), pattern
    return pattern[len(head) : len(pattern) - len(tail)]


def tables() -> dict[str, str]:
    """The words of each pattern as `word_tables.rs` holds them."""
    whole = (r"\b(", r")\b")
    backs, starts = one(local.BACKS_OUT.pattern, "^(", ")$"), r"|don['’]?t\b.*|keep\b.*"
    anywhere, encryption = local.RISKY_I18N_PLAIN.pattern, "암호(?!화)"
    short = r"|\b(pin|key|keys|id|ids|dob|otp)\b"
    assert backs.count(starts) == 1 and anywhere.count(encryption) == 1
    return {
        "RISKY": f"{one(local.RISKY.pattern, *whole)}|{one(local.RISKY_I18N.pattern, *whole)}",
        "RISKY_ANYWHERE": anywhere.replace(encryption, r"암호(?:[^화]|\Z)"),
        "MILD": one(local.MILD.pattern, *whole),
        "BACKS_OUT": backs.replace(starts, ""),
        "BACKS_OUT_AT_START": "don['’]?t|keep",
        "IMPERATIVE": f"{one(local.IMPERATIVE.pattern, *whole)}|{one(local.IMPERATIVE_I18N.pattern, *whole)}",
        "IMPERATIVE_ANYWHERE": local.IMPERATIVE_I18N_PLAIN.pattern,
        "SENSITIVE_ANYWHERE": one(gate.SENSITIVE_FIELD.pattern, "", short),
        "SENSITIVE": one(short, r"|\b(", r")\b"),
    }


def spellings(tree) -> list[str]:
    """Every text a pattern matches: a space where it takes any run of them, "-" where it takes one or nothing."""
    out = [""]
    for op, arg in tree:
        if op is sre.LITERAL:
            more = [chr(arg)]
        elif op is sre.BRANCH:
            more = [s for branch in arg[1] for s in spellings(branch)]
        elif op is sre.SUBPATTERN:
            more = spellings(arg[-1])
        elif op is sre.MAX_REPEAT:
            low, high, inner = arg
            times = {low, min(high, low + 1)}
            more = [s * n for n in times for s in spellings(inner)]
        elif op is sre.IN:
            more = [" " if kind is sre.CATEGORY else chr(value) for kind, value in arg]
        elif op in (sre.AT, sre.ASSERT_NOT):
            more = [""]
        else:
            raise SystemExit(f"a construct this does not spell out: {op}")
        out = [a + b for a in out for b in more]
    return sorted(set(out))


def table_words() -> list[str]:
    patterns = [local.RISKY, local.RISKY_I18N, local.RISKY_I18N_PLAIN, local.MILD, local.IMPERATIVE]
    patterns += [local.IMPERATIVE_I18N, local.IMPERATIVE_I18N_PLAIN, gate.SENSITIVE_FIELD]
    words = [s for p in patterns for s in spellings(_parser.parse(p.pattern))]
    backs = tables()["BACKS_OUT"].split("|") + ["don't save", "don’t", "dont x", "keep it", "keep", "donty", "keeper"]
    return list(dict.fromkeys(words + backs))


IMITATES = {latin: chr(look) for look, latin in local._LOOKALIKES.items()}
WIDE = {c: c + 0xFEE0 for c in range(0x21, 0x7F)}


def disguises(word: str, rng: random.Random) -> list[str]:
    """How an app, a page or a language spells a word otherwise, and longer words that hold it."""
    cut = rng.randint(1, len(word))
    return [
        word,
        word.upper(),
        word.title(),
        f"x {word} y",
        f"x{word}",
        f"{word}y",
        f"my_{word}_1",
        f"{word}\n",
        unicodedata.normalize("NFD", word),
        word[:cut] + rng.choice("\u200b\u00ad\u2060\ufe0f\u034f") + word[cut:],
        word[:cut] + rng.choice("\u0301\u0307\u0327") + word[cut:],
        "".join(IMITATES.get(c, c) for c in word),
        word.translate(WIDE),
    ]


def literals() -> list[str]:
    """Every text in the Python tests of these rules."""
    out = []
    for pattern in TESTS:
        for path in sorted((ROOT / "tests").glob(pattern)):
            tree = ast.parse(path.read_text(encoding="utf-8"))
            out += [n.value for n in ast.walk(tree) if isinstance(n, ast.Constant) and isinstance(n.value, str)]
    return [s for s in out if 0 < len(s) <= 200]


def mixes(words: list[str], rng: random.Random) -> list[str]:
    """Words of every table next to each other, to letters of any script and to signs."""
    signs = [" ", "", "_", "-", ".", "1", "\n", "\u200d", "\u0301", "’", "  ", "\u00a0", "/", "pagó", "é", "ї", "\u1c80"]
    out = []
    for _ in range(3000):
        parts = [rng.choice([rng.choice(words), chr(rng.choice(LETTERS)), rng.choice(signs)]) for _ in range(5)]
        out.append("".join(parts)[:120])
    return out


def answers(text: str) -> int:
    """What each check says, a bit each."""
    return (
        local.risky(text)
        | bool(local.MILD.search(text)) << 1
        | local.imperative(text) << 2
        | bool(local.BACKS_OUT.match(text.strip())) << 3
        | gate.fast_name_ok(text) << 4
        | any(bool(gate.SENSITIVE_FIELD.search(r)) for r in local.readings(text)) << 5
    )


def folds() -> dict[str, str]:
    """What IGNORECASE matches for each letter of the patterns that use it."""
    patterns = [local.RISKY, local.RISKY_I18N, local.RISKY_I18N_PLAIN, local.MILD, local.BACKS_OUT]
    patterns += [local.IMPERATIVE, local.IMPERATIVE_I18N, local.IMPERATIVE_I18N_PLAIN]
    every = "".join(map(chr, LETTERS))
    letters = sorted({c for p in patterns for c in p.pattern if c.isalpha()})
    return {c: "".join(re.findall(c, every, re.I)) for c in letters}


def unseen() -> str:
    """Every character that a word may hide."""
    every = (chr(cp) for cp in range(0x110000) if not 0xD800 <= cp < 0xE000)
    return "".join(c for c in every if local.readings(f"se{c}nd")[0] == "send")


KINDS = {"LATIN": "Latin", "CYRILLIC": "Cyrillic"}


def scripts() -> str:
    """The letters `fast_name_ok` knows the script of, as Rust ranges."""
    ranges: list[list] = []
    last = None
    for cp in LETTERS:
        name = unicodedata.name(chr(cp), "")
        script = next((s for s in gate._KNOWN_SCRIPTS if name.startswith(s)), None)
        kind = script and KINDS.get(script, "Other")
        # A gap with no letter in it does not end a range.
        if kind is not None and kind == last:
            ranges[-1][1] = cp
        elif kind is not None:
            ranges.append([cp, cp, kind])
        last = kind
    rows = "\n".join(f"    ('\\u{{{a:x}}}', '\\u{{{b:x}}}', {kind})," for a, b, kind in ranges)
    return f"""//! Which letters belong to a script the word lists cover.
//!
//! The ranges are generated by `tests/fixtures/words.py` from the names in
//! Python's `unicodedata`: do not edit them. What is no letter may fall inside
//! a range.

use Script::{{Cyrillic, Latin, Other}};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Script {{
    Latin,
    Cyrillic,
    /// Arabic, Devanagari, Chinese, Japanese or Korean.
    Other,
}}

/// The script of a letter, or `None` when the word lists do not cover it
/// (Greek, Thai, Hebrew ...).
pub(crate) fn script(letter: char) -> Option<Script> {{
    let after = RANGES.partition_point(|&(first, ..)| first <= letter);
    let &(_, last, script) = RANGES.get(after.checked_sub(1)?)?;
    (letter <= last).then_some(script)
}}

#[rustfmt::skip]
const RANGES: &[(char, char, Script)] = &[
{rows}
];

#[cfg(test)]
mod tests {{
    use freefall_pycompat::unicode::is_letter;

    use super::*;

    #[test]
    fn every_letter_has_the_script_python_names() {{
        let words = crate::testing::words();
        let mut letters = ('\\0'..=char::MAX).filter(|&c| is_letter(c));
        for run in words["letters"].as_array().unwrap() {{
            let [first, last] = [&run[0], &run[1]].map(|cp| cp.as_u64().unwrap() as u32);
            for cp in first..=last {{
                let letter = letters.next().unwrap();
                let got = script(letter).map_or(String::new(), |s| format!("{{s:?}}"));
                assert_eq!((letter as u32, got.as_str()), (cp, run[2].as_str().unwrap()));
            }}
        }}
        assert_eq!(letters.next(), None);
    }}
}}
"""


def letter_scripts() -> list[list]:
    """The script of every letter, as runs, to check the ranges with."""
    runs: list[list] = []
    for cp in LETTERS:
        name = unicodedata.name(chr(cp), "")
        script = next((s for s in gate._KNOWN_SCRIPTS if name.startswith(s)), None)
        kind = KINDS.get(script, "Other") if script else ""
        if runs and runs[-1][1] == cp - 1 and runs[-1][2] == kind:
            runs[-1][1] = cp
        else:
            runs.append([cp, cp, kind])
    return runs


def main() -> None:
    assert unicodedata.unidata_version == "15.1.0", "run it with Python 3.13"
    rng = random.Random(1206)
    words = table_words()
    texts = literals() + [d for w in words for d in disguises(w, rng)] + mixes(words, rng)
    texts = list(dict.fromkeys(texts))
    odd = rng.sample([t for t in texts if not t.isascii()], 600)
    data = {
        "tables": tables(),
        "folds": folds(),
        "unseen": unseen(),
        "lookalikes": {chr(look): latin for look, latin in local._LOOKALIKES.items()},
        "letters": letter_scripts(),
        "texts": [[t, answers(t)] for t in texts],
        "readings": [[t, local.readings(t)] for t in odd],
    }
    FIXTURE.write_text(json.dumps(data, ensure_ascii=False, separators=(",", ":")) + "\n", encoding="utf-8")
    SCRIPTS.write_text(scripts(), encoding="utf-8")


if __name__ == "__main__":
    main()
