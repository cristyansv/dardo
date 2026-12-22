//! Where a text breaks into lines, so that no short word is left alone.

/// In search of the width at which the lines are as long as each other.
const STEPS: usize = 7;
/// Of a longer text only its end can look out of balance.
const END: usize = 8;

/// For a text that is all there. It takes no more lines than in the widest
/// room, and no more room than that needs. `lines`: how it breaks in so much.
pub(crate) fn balanced(text: &str, widest: f64, lines: impl Fn(&str, f64) -> Vec<String>) -> Vec<String> {
    let mut all = lines(text, widest);
    let mut best = all.split_off(all.len().saturating_sub(END));
    let end = best.concat();
    let (mut narrow, mut wide) = (widest / 2.0, widest);
    for _ in 0..if best.len() > 1 { STEPS } else { 0 } {
        let middle = (narrow + wide) / 2.0;
        let tried = lines(&end, middle);
        if tried.len() > best.len() {
            narrow = middle;
        } else {
            (best, wide) = (tried, middle);
        }
    }
    all.extend(best);
    all
}

/// For a text that goes on. `before`: its lines so far, which stay as they are
/// where the text is the same. `lines`: how it breaks in the room there is.
pub(crate) fn going_on(before: &[String], text: &str, lines: impl Fn(&str) -> Vec<String>) -> Vec<String> {
    let mut done: Vec<String> = Vec::new();
    let mut rest = text;
    // The last one was not full yet.
    for line in before.iter().take(before.len().saturating_sub(1)) {
        let Some(more) = rest.strip_prefix(line.as_str()) else {
            break;
        };
        done.push(line.clone());
        rest = more;
    }
    loop {
        let next = lines(rest);
        let [line, _, ..] = next.as_slice() else {
            done.extend(next);
            return done;
        };
        let (line, more) = rest.split_at(kept(line).len());
        done.push(line.to_owned());
        rest = more;
    }
}

/// The last word of a full line goes to the next one with the word that had no
/// room, which would be alone there. A line of only a few words keeps it, and
/// so does one that ends where its writer wanted.
fn kept(line: &str) -> &str {
    if line.ends_with('\n') || line.split_whitespace().count() < 4 {
        return line;
    }
    match line.trim_end().rfind(char::is_whitespace) {
        Some(space) => &line[..=space],
        None => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whole words, each letter as wide as one.
    fn lines(text: &str, room: f64) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        for word in text.split_inclusive([' ', '\n']) {
            match lines.last_mut() {
                Some(last) if !last.ends_with('\n') && (last.len() + word.trim_end().len()) as f64 <= room => {
                    last.push_str(word);
                }
                _ => lines.push(word.to_owned()),
            }
        }
        lines
    }

    #[test]
    fn no_word_is_alone_at_the_end() {
        let text = "Move 214 messages from last year to the bin?";
        let set = |room: f64| balanced(text, room, lines);
        assert_eq!(lines(text, 40.0), ["Move 214 messages from last year to the ", "bin?"]);
        assert_eq!(set(40.0), ["Move 214 messages from ", "last year to the bin?"]);
        assert_eq!(set(100.0), [text], "one line stays one");
        let long = "one more thing about the budget ".repeat(12);
        let (plain, set) = (lines(&long, 40.0), balanced(&long, 40.0, lines));
        assert_eq!((set.len(), set.concat()), (plain.len(), long));
        assert_eq!(
            set[..plain.len() - END],
            plain[..plain.len() - END],
            "its start is as it was"
        );
    }

    #[test]
    fn what_has_broken_stays_while_more_words_come() {
        let all = "open the budget and send it to the whole team before the end of the day please";
        let on = |before: &[String], text: &str| going_on(before, text, |text| lines(text, 20.0));
        assert_eq!(on(&[], "open the budget and "), ["open the budget and "]);
        assert_eq!(on(&[], "open the budget and send"), ["open the budget ", "and send"]);
        let mut before = Vec::new();
        for (end, _) in all.match_indices(' ').chain([(all.len(), "")]) {
            let now = on(&before, &all[..end]);
            assert_eq!(now.concat(), all[..end]);
            assert!(now.iter().zip(&before).filter(|(now, then)| now != then).count() <= 1);
            before = now;
        }
        assert_eq!(before, on(&[], all), "it is as if all of it had come at once");
        assert!(
            before.iter().all(|line| line.split_whitespace().count() > 1),
            "{before:?}"
        );
    }

    #[test]
    fn a_text_goes_on_from_lines_of_any_length() {
        let before = ["open the ".to_owned(), "budget and".to_owned()];
        let on = |text: &str| going_on(&before, text, |text| lines(text, 20.0));
        assert_eq!(on("open the budget and send"), ["open the ", "budget and send"]);
        assert_eq!(on("open a budget and"), ["open a budget and"], "it was heard wrong");
        assert_eq!(on("open"), ["open"]);
        assert_eq!(on(""), Vec::<String>::new());
    }

    #[test]
    fn a_line_that_its_writer_ended_is_left_alone() {
        let on = |text: &str| going_on(&[], text, |text| lines(text, 40.0));
        assert_eq!(on("one two three four\nfive"), ["one two three four\n", "five"]);
        assert_eq!(on("one two three four\n"), ["one two three four\n"]);
    }
}
