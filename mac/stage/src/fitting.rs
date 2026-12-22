//! Long words in little room.

/// As many whole words from the start as there is room for, with dots for the
/// others. `fits` tells whether there is room for a text.
pub(crate) fn fitted(text: &str, fits: impl Fn(&str) -> bool) -> String {
    if fits(text) {
        return text.to_owned();
    }
    let spaces = text.char_indices().filter(|(_, letter)| letter.is_whitespace());
    let spaces: Vec<usize> = spaces.map(|(at, _)| at).collect();
    // With so many of the spaces.
    let cut = |with: usize| format!("{}…", text[..spaces[with]].trim_end());
    let (mut fitting, mut unknown) = (0, spaces.len());
    while fitting < unknown {
        let middle = usize::midpoint(fitting, unknown);
        if fits(&cut(middle)) {
            fitting = middle + 1;
        } else {
            unknown = middle;
        }
    }
    fitting.checked_sub(1).map_or("…".to_owned(), cut)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    const TEXT: &str = "one two  three\nfour five";

    fn letters(most: usize) -> impl Fn(&str) -> bool {
        move |text| text.chars().count() <= most
    }

    #[test]
    fn a_text_that_fits_stays_as_it_is() {
        assert_eq!(fitted(TEXT, letters(100)), TEXT);
        assert_eq!(fitted("", letters(0)), "");
    }

    #[test]
    fn it_loses_whole_words() {
        let fit = |most: usize| fitted(TEXT, letters(most));
        assert_eq!(fit(23), "one two  three\nfour…");
        assert_eq!(fit(10), "one two…");
        assert_eq!(fit(2), "…", "there is no room for a word");
    }

    #[test]
    fn it_does_not_try_every_word() {
        let text = "word ".repeat(1000);
        let tries = Cell::new(0);
        let fits = |text: &str| {
            tries.set(tries.get() + 1);
            text.len() < 100
        };
        assert_eq!(fitted(&text, fits).len(), 97);
        assert!(tries.get() <= 12, "{}", tries.get());
    }
}
