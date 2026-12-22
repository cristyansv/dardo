//! What an answer is about. The model writes stars around it, and nobody sees
//! those: it stands out by how it looks.

use std::ops::Range;

use crate::answer::Run;

/// Signs that stand around words, and are not what a text is about.
const AROUND: &str = ".,;:!?…¡¿\"'`“”‘’«»()[]。，；：！？、「」『』（）";
/// A sentence can have them after its last sign.
const CLOSES: &str = "\"'”’»)";

/// A text without its stars, and what stands out of it: so many letters, from
/// the first one on. More of it may come. A star at its end is the first of
/// two, and what is open there is about to be closed.
pub(crate) fn read(text: &str) -> (String, Vec<Range<usize>>) {
    let all: Vec<char> = text.chars().collect();
    let mut words: Vec<char> = Vec::with_capacity(all.len());
    let mut bold = Vec::new();
    let mut open = None;
    let (mut is_slanted, mut is_code) = (false, false);
    let mut at = 0;
    for signs in all.chunk_by(|one, next| (*one, *next) == ('*', '*')) {
        let before = words.last().copied();
        at += signs.len();
        let is_mark = || signs.len() > 1 || is_mark(before, all.get(at).copied(), is_slanted);
        if signs[0] != '*' || is_code || !is_mark() {
            is_code ^= signs[0] == '`';
            words.extend(signs);
            continue;
        }
        is_slanted ^= signs.len() % 2 == 1;
        if signs.len() / 2 % 2 == 1 {
            match open.take() {
                Some(from) => bold.push(from..words.len()),
                None => open = Some(words.len()),
            }
        }
    }
    bold.extend(open.map(|from| from..words.len()));
    let stressed = picked(&words, bold);
    let words: String = words.into_iter().collect();
    (words.trim_end().to_owned(), stressed)
}

/// Whether one star is there for what is beside it. It can also be a product,
/// or lead to a footnote.
fn is_mark(before: Option<char>, after: Option<char>, is_open: bool) -> bool {
    let Some(after) = after else { return true };
    if is_open {
        before.is_some_and(|before| !before.is_whitespace())
    } else {
        !after.is_whitespace() && !before.is_some_and(char::is_alphanumeric)
    }
}

/// Of what is bold, only the first in each sentence, and none of the signs
/// around it: where all stands out, nothing does.
pub(crate) fn picked(words: &[char], bold: Vec<Range<usize>>) -> Vec<Range<usize>> {
    let mut picked: Vec<Range<usize>> = Vec::new();
    for part in bold.into_iter().filter_map(|part| bare(words, part)) {
        let is_first = picked
            .last()
            .is_none_or(|last| (last.start..part.start).any(|at| is_end(words, at)));
        if is_first {
            picked.push(part);
        }
    }
    picked
}

/// `None`: there are no letters in it.
fn bare(words: &[char], part: Range<usize>) -> Option<Range<usize>> {
    let is_letter = |sign: &char| !sign.is_whitespace() && !AROUND.contains(*sign);
    let letters = &words[part.clone()];
    let first = letters.iter().position(is_letter)?;
    let last = letters.iter().rposition(is_letter)?;
    Some(part.start + first..part.start + last + 1)
}

/// Whether a sentence ends there. After "9 a.m. or later" it does not.
fn is_end(words: &[char], at: usize) -> bool {
    match words[at] {
        '\n' | '。' | '！' | '？' => true,
        '.' | '!' | '?' | '…' => {
            let mut after = words[at + 1..].iter().skip_while(|sign| CLOSES.contains(**sign));
            let is_free = after.next().is_none_or(|sign| sign.is_whitespace());
            let next = after.find(|sign| !sign.is_whitespace());
            is_free && !next.is_some_and(|sign| sign.is_lowercase())
        }
        _ => false,
    }
}

/// Where such words are, so many letters from the first one on. Those side by
/// side are one part.
pub(crate) fn joined(runs: &[Run], is_such: impl Fn(&Run) -> bool) -> Vec<Range<usize>> {
    let mut parts: Vec<Range<usize>> = Vec::new();
    let mut at = 0;
    for run in runs {
        let from = at;
        at += run.text.chars().count();
        match parts.last_mut() {
            _ if !is_such(run) => {}
            Some(last) if last.end == from => last.end = at,
            _ => parts.push(from..at),
        }
    }
    parts
}

/// Where a line belongs under them: under what stands out, if that is a few
/// words. None is under the signs around it, nor under code: it is on a cap.
pub(crate) fn lined(runs: &[Run]) -> Vec<Range<usize>> {
    let words: Vec<char> = runs.iter().flat_map(|run| run.text.chars()).collect();
    let parts = joined(runs, |run| run.bold && !run.code).into_iter();
    parts.filter_map(|part| bare(&words, part)).filter(are_few).collect()
}

/// Under about as many letters as fit side by side, a line looks like that of
/// a link.
pub(crate) fn are_few(letters: &Range<usize>) -> bool {
    letters.len() <= 40
}

/// The same words, and bold is what stands out. `from`: so many letters of the
/// text are before them.
pub(crate) fn weigh(runs: &[Run], from: usize, stressed: &[Range<usize>]) -> Vec<Run> {
    let mut weighed: Vec<Run> = Vec::new();
    let letters = runs
        .iter()
        .flat_map(|run| run.text.chars().map(move |letter| (run, letter)));
    for (at, (run, letter)) in letters.enumerate() {
        let bold = stressed.iter().any(|part| part.contains(&(from + at)));
        match weighed.last_mut() {
            Some(last) if (last.bold, last.italic, last.code) == (bold, run.italic, run.code) => last.text.push(letter),
            _ => weighed.push(Run {
                text: letter.into(),
                bold,
                ..*run
            }),
        }
    }
    weighed
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With what stands out in brackets.
    fn seen(text: &str) -> String {
        let (words, stressed) = read(text);
        let plain = Run {
            text: words,
            ..Run::default()
        };
        let runs = weigh(&[plain], 0, &stressed).into_iter();
        runs.map(|run| if run.bold { format!("[{}]", run.text) } else { run.text })
            .collect()
    }

    #[test]
    fn what_the_model_stresses_stands_out() {
        for (text, all) in [
            ("A las **cuatro**, con el equipo.", "A las [cuatro], con el equipo."),
            ("Quedan **214 correos.**", "Quedan [214 correos]."),
            ("**Jorge**", "[Jorge]"),
            ("Son **«tres»** y ya", "Son «[tres]» y ya"),
            ("It is ***now***.", "It is [now]."),
            ("It is **5 * 3 = 15** and **x**", "It is [5 * 3 = 15] and x"),
            ("Para ** las 10 ** nada", "Para  [las 10]  nada"),
            ("会议在**「四点」**开始。", "会议在「[四点]」开始。"),
            ("הפגישה ב־**16:00**.", "הפגישה ב־[16:00]."),
            ("Nothing of **** or **.** it", "Nothing of  or . it"),
            ("Just words.", "Just words."),
            ("Hecho.", "Hecho."),
            ("", ""),
        ] {
            assert_eq!(seen(text), all, "{text}");
        }
    }

    #[test]
    fn a_line_belongs_under_what_stands_out_and_not_under_signs_or_code() {
        let run = |text: &str| Run {
            text: text.trim_matches(['*', '`']).to_owned(),
            bold: text.starts_with('*'),
            code: text.ends_with('`'),
            italic: text.ends_with("1"),
        };
        for (runs, lined) in [
            (&["It is at ", "*four*", ", with Ana."][..], &["four"][..]),
            (
                &["*One *", "*slanted 1", "* part*", " and", "* more*"],
                &["One slanted 1 part", "more"],
            ),
            (&["*Open *", "*notes.md`", "* now.*"], &["Open", "now"]),
            (&["*!*"], &[]),
            (&["It is ", "*the twelve-month plan for two of the design team*"], &[]),
        ] {
            let runs: Vec<Run> = runs.iter().map(|text| run(text)).collect();
            let words: Vec<char> = runs.iter().flat_map(|run| run.text.chars()).collect();
            let parts = super::lined(&runs).into_iter();
            let parts: Vec<String> = parts.map(|part| words[part].iter().collect()).collect();
            assert_eq!(parts, lined);
        }
    }

    #[test]
    fn one_thing_stands_out_in_a_sentence() {
        for (text, all) in [
            ("**Ana** and **Bo** come.", "[Ana] and Bo come."),
            ("**Ana** comes. **Bo** does not!", "[Ana] comes. [Bo] does not!"),
            ("From **9 a.m.** to **5 p.m.**", "From [9 a.m]. to 5 p.m."),
            ("It is **3.5** or **4**", "It is [3.5] or 4"),
            ("Say “**no.**” **Now**", "Say “[no].” [Now]"),
            ("- **10:00** Ana\n- **11:00** Bo", "- [10:00] Ana\n- [11:00] Bo"),
            ("**四点**。**五点**也行", "[四点]。[五点]也行"),
        ] {
            assert_eq!(seen(text), all, "{text}");
        }
    }

    #[test]
    fn no_star_shows_while_the_words_come() {
        let text = "A las **cuatro**, *quizá*, en `a*b`. O a las ***cinco***.";
        let mut last = String::new();
        for end in (0..text.len()).filter(|at| text.is_char_boundary(*at)) {
            let (now, _) = read(&text[..end]);
            assert!(!now.replace("a*", "").contains('*'), "{now}");
            assert!(now.starts_with(&last), "{now:?} after {last:?}");
            last = now;
        }
        for (text, all) in [
            ("A las *", "A las"),
            ("A las **", "A las"),
            ("A las **cu", "A las [cu]"),
            ("**cuatro*", "[cuatro]"),
        ] {
            assert_eq!(seen(text), all, "{text}");
        }
    }

    #[test]
    fn a_star_that_is_no_mark_stays() {
        for text in [
            "2 * 3 = 6",
            "5*3",
            "Price*, with tax",
            "Run `ls *.rs **/*.md`",
            "a_b and __c__",
        ] {
            assert_eq!(seen(text), text);
        }
        assert_eq!(seen("It is *here*, not *there*"), "It is here, not there");
    }
}
