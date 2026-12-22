//! Many ways to say one thing, in one line: `a|b` is one of them, and what
//! stands in brackets may be left out.

/// Whether the words are one of the ways in `pattern`.
pub fn fits(pattern: &str, words: &[&str]) -> bool {
    let pattern = pattern.trim_start();
    if pattern.is_empty() {
        return words.is_empty();
    }
    if let Some((optional, rest)) = pattern.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
        let with = |taken| fits(optional, &words[..taken]) && fits(rest, &words[taken..]);
        return fits(rest, words) || (1..=words.len()).any(with);
    }
    let (one_of, rest) = pattern.split_once(' ').unwrap_or((pattern, ""));
    let fits_first = |word: &str| one_of.split('|').any(|one| one == word);
    matches!(words, [first, words @ ..] if fits_first(first) && fits(rest, words))
}

#[cfg(test)]
pub mod testing {
    /// Every way in `pattern`, in words.
    pub fn ways(pattern: &str) -> Vec<String> {
        let pattern = pattern.trim_start();
        if pattern.is_empty() {
            return vec![String::new()];
        }
        let (parts, rest) = match pattern.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
            Some((optional, rest)) => ([ways(optional), vec![String::new()]].concat(), rest),
            None => {
                let (one_of, rest) = pattern.split_once(' ').unwrap_or((pattern, ""));
                (one_of.split('|').map(String::from).collect(), rest)
            }
        };
        let after = ways(rest);
        let joined = |part: &String| {
            after
                .iter()
                .map(move |rest| format!("{part} {rest}").trim().to_owned())
                .collect()
        };
        parts.iter().flat_map(|part| -> Vec<String> { joined(part) }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_is_all_its_ways_and_no_other() {
        let pattern = "close [the|this] [current one of] tab|page";
        let ways = testing::ways(pattern);
        assert_eq!(ways.len(), 3 * 2 * 2);
        assert!(ways.contains(&"close this current one of page".into()) && ways.contains(&"close tab".into()));
        let fits = |said: &str| fits(pattern, &said.split(' ').collect::<Vec<_>>());
        assert!(ways.iter().all(|way| fits(way)));
        for said in [
            "close",
            "tab",
            "close the",
            "close the this tab",
            "close current tab",
            "close tab page",
            "the tab",
        ] {
            assert!(!fits(said), "{said}");
        }
    }
}
