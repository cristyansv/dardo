//! What the user asked for, in their own words.
//!
//! A line that sends, deletes or closes something runs when they said so, and
//! asks when nobody did. What pays asks whatever they said. What they said not
//! to do waits for a yes, and so does all of it when they want to be asked
//! first.
//!
//! Only what they said or wrote themselves may be read here: never what a
//! page, a model or another program says.

use std::mem::take;
use std::sync::LazyLock;

use freefall_text::tongue::Tongue;
use freefall_text::unicode::without_marks;
use regex::Regex;

use crate::dictated::Text;
use crate::effect::{Effect, Effects};
use crate::linear::build;
use crate::reading::normalize;
use crate::word_tables as tables;

/// What stands for a name in braces.
const NAMES: [(&str, &str); 9] = [
    // "envíaselo", "bórralas"
    ("{it}", "(?:me|te|se|nos|os)?(?:l[aoe]s?)?"),
    // The same, but not for who talks: "respóndele", no "respóndeme".
    ("{them}", "(?:se|nos|os)?(?:l[aoe]s?)?"),
    ("{to_them}", "(?:les?|sel[oa]s?)"),
    ("{me}", "(?:me|te|se|nos|os)?"),
    ("{someone}", r"\w+"),
    (
        "{first}",
        "(?:^|(?:and|then|please|to|you|just|now|y|luego|entonces|favor|oye|freefall) )",
    ),
    (
        "{now}",
        r"(?:$| (?:nada|todavia|aun|de momento|por ahora|hoy|anything|yet|now|for now|today|back)\b)",
    ),
    (
        "{digas}",
        "(?:digas|escribas|respondas|contestes|avises|preguntes|pidas)",
    ),
    (
        "{envio}",
        "(?:envio|enviare|mando|mandare|doy|publico|paso|digo|contesto)",
    ),
];

static REQUESTS: LazyLock<Vec<(Effect, Regex)>> = LazyLock::new(|| {
    let read = |(effect, words): &(Effect, &[&str])| (*effect, word(words));
    tables::REQUESTS.iter().map(read).collect()
});
static RETURN: LazyLock<Regex> = LazyLock::new(|| word(tables::RETURN));
static NOT_THAT: LazyLock<Regex> = LazyLock::new(|| word(tables::NOT_THAT));
static NOTHING_SENT: LazyLock<Regex> = LazyLock::new(|| begins(tables::NOTHING_SENT));
static NOTHING_DONE: LazyLock<Regex> = LazyLock::new(|| begins(tables::NOTHING_DONE));
static THEMSELVES: LazyLock<Regex> = LazyLock::new(|| begins(tables::THEMSELVES));
static NOTHING_OF_IT: LazyLock<Regex> = LazyLock::new(|| word(tables::NOTHING_OF_IT));
static GIVES: LazyLock<Regex> = LazyLock::new(|| word(tables::GIVES));
static MONEY: LazyLock<Regex> = LazyLock::new(|| {
    let (signs, money) = (tables::CURRENCY_SIGNS, tables::MONEY.join("|"));
    pattern(&format!(r"[{signs}]|^(?:{money}|{})$", tables::CURRENCIES))
});
static NOT_MONEY: LazyLock<Regex> = LazyLock::new(|| word(&[tables::NOT_MONEY]));
static TAKES_BACK: LazyLock<Regex> = LazyLock::new(|| whole(&format!("(?:{})", tables::TAKES_BACK)));
static CLAUSE: LazyLock<Regex> = LazyLock::new(|| pattern(r"[.,;:!?¡¿()…]+|\b(?:pero|but|sino|mejor)\b"));
static ONLY_WRITTEN: LazyLock<Regex> = LazyLock::new(|| word(&[tables::ONLY_WRITTEN]));
static WRITTEN_GOES_OUT: LazyLock<Regex> = LazyLock::new(|| word(&[tables::WRITTEN_GOES_OUT]));

pub(crate) fn pattern(pattern: &str) -> Regex {
    let named = |text: String, (name, stands_for): &(&str, &str)| text.replace(name, stands_for);
    build(&NAMES.iter().fold(pattern.to_owned(), named))
}

/// Any of these, as words of their own.
pub(crate) fn word(words: &[&str]) -> Regex {
    pattern(&format!(r"\b(?:{})\b", words.join("|")))
}

/// A clause that begins with any of these: "please don't text her".
fn begins(words: &[&str]) -> Regex {
    pattern(&format!("^(?:(?:{}) )*(?:{})", tables::BEFORE_A_NO, words.join("|")))
}

fn whole(text: &str) -> Regex {
    pattern(&format!("^{text}$"))
}

/// What the lines of a task may do without a question.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AskedFor {
    wants: Wants,
    /// The task is in the words of the user. If not, they can only say no to it.
    is_theirs: bool,
    /// Another program wants it, and they may not even know.
    by_a_program: bool,
    /// Their words name the key or the click, and nothing else runs.
    is_the_line: bool,
    /// They said it in this language, and are asked in it.
    tongue: Tongue,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Wants {
    effects: Effects,
    /// The Return key, whatever it does there.
    by_return: bool,
    /// They said not to do that, or not yet.
    refused: Effects,
    /// The same, until they said yes to whatever it was.
    lifted: Effects,
    /// Whatever waited when they said "no" or "wait" and named nothing.
    stopped: Effects,
    asks_first: bool,
    text: Text,
}

impl AskedFor {
    /// In the user's own words, the last ones last, each time they spoke on a
    /// line of its own.
    pub fn in_words(words: &str) -> AskedFor {
        let said = plain(words);
        let mut wants = Wants::default();
        for line in said.lines() {
            wants.follow(line);
        }
        // "Yes" says it all, and what it is about is on the screen.
        if said.lines().last().is_some_and(|line| APPROVES.is(line)) {
            wants.extend(Wants::all());
            wants.lifted = take(&mut wants.refused);
            wants.stopped.clear();
            wants.text = Text::GoesOut;
        }
        wants.asks_first = asks_first(words);
        AskedFor {
            wants,
            is_theirs: true,
            ..AskedFor::default()
        }
        .in_the_tongue_of(words)
    }

    /// `told`: what the model said right before the last thing they said. A yes to
    /// "Shall I add a title?" leaves "don't send it yet" as it was.
    pub fn to(mut self, told: &str) -> AskedFor {
        if !told.is_empty() {
            let (wants, offers) = (&mut self.wants, offers(told));
            wants.lifted.retain(|effect| !offers.contains(effect));
            wants.effects.retain(|effect| !wants.lifted.contains(effect));
            wants.by_return &= !wants.lifted.contains(&Effect::Sends);
            wants.refused.append(&mut wants.lifted);
        }
        self
    }

    /// The line itself is what they said: "close the tab".
    pub fn this_line() -> AskedFor {
        AskedFor {
            wants: Wants::all(),
            is_theirs: true,
            is_the_line: true,
            ..AskedFor::default()
        }
    }

    /// The same, and the lines write what they dictated and send it.
    pub fn this_message() -> AskedFor {
        AskedFor {
            is_the_line: false,
            ..AskedFor::this_line()
        }
    }

    /// The same, and the line writes what they dictated: that sends nothing.
    pub fn this_text() -> AskedFor {
        let mut asked = AskedFor::this_line();
        asked.wants.text = Text::Stays(String::new());
        asked
    }

    pub fn by_a_program() -> AskedFor {
        AskedFor {
            by_a_program: true,
            ..AskedFor::default()
        }
    }

    /// They went on, in these words.
    pub fn hears(&mut self, words: &str) {
        for line in plain(words).lines() {
            self.wants.follow(line);
        }
        self.wants.asks_first |= asks_first(words);
        words.lines().for_each(|line| self.tongue.hears(line));
    }

    /// They said this while it was done, and not to whoever does it: that can
    /// take back what they asked for, and is no request for more.
    pub fn overhears(&mut self, words: &str) {
        let before = self.wants.clone();
        self.hears(words);
        self.wants.effects.retain(|effect| before.effects.contains(effect));
        self.wants.by_return &= before.by_return;
        self.wants.text = before.text;
    }

    /// `words`: what they said last, each time on a line of its own. It may be
    /// more than what they ask for now: "Slack" is of any language.
    pub fn in_the_tongue_of(mut self, words: &str) -> AskedFor {
        words.lines().for_each(|line| self.tongue.hears(line));
        self
    }

    pub(crate) fn tongue(&self) -> Tongue {
        self.tongue
    }

    /// `None`: nobody knows what the user wants.
    pub(crate) fn effects(&self) -> Option<&Effects> {
        self.is_theirs.then_some(&self.wants.effects)
    }

    /// They spoke of money that has to go out.
    pub(crate) fn pays(&self) -> bool {
        self.effects().is_some_and(|wants| wants.contains(&Effect::Pays))
    }

    /// Whether a line that does all this is what they asked for.
    pub(crate) fn covers(&self, does: &Effects, is_return: bool) -> bool {
        // What goes out may be the money.
        let may_pay = does.contains(&Effect::Pays) || (self.pays() && does.contains(&Effect::Sends));
        let wants = &self.wants;
        self.is_theirs && !may_pay && (is_return && wants.by_return || does.is_subset(&wants.effects))
    }

    /// They named this key or click themselves and see what it does. A Return can
    /// also begin a new line.
    pub(crate) fn names_it(&self, is_return: bool) -> bool {
        let is_for_the_key = self.wants.by_return && !self.wants.effects.contains(&Effect::Sends);
        self.is_the_line || is_return && is_for_the_key
    }

    /// What becomes of a text that they dictated.
    pub(crate) fn text(&self) -> &Text {
        match self.wants.asks_first {
            // They are asked about that.
            true => &Text::GoesOut,
            false => &self.wants.text,
        }
    }

    /// Whether a line that does all this waits for their yes, however they hear
    /// of the others. `None`: nobody knows what it does.
    pub(crate) fn waits_for(&self, does: Option<&Effects>) -> bool {
        let pays = does.is_some_and(|does| does.contains(&Effect::Pays));
        // Money that they never spoke of.
        let is_theirs_to_say = pays && !self.pays() || self.by_a_program;
        is_theirs_to_say || self.objects(does).is_some()
    }

    /// What they said against doing it just like that.
    pub(crate) fn objects(&self, does: Option<&Effects>) -> Option<&'static str> {
        match self.wants.refuses(does) {
            true => Some("the user said not to"),
            false => self.wants.asks_first.then_some("the user wants to be asked first"),
        }
    }
}

impl Wants {
    /// What a yes can be about. Money takes more than that.
    fn all() -> Wants {
        use Effect::{Closes, Deletes, Leaves, Sends, SignsIn};
        Wants {
            effects: [Sends, Deletes, SignsIn, Leaves, Closes].into(),
            by_return: true,
            text: Text::GoesOut,
            ..Wants::default()
        }
    }

    /// Not now, whatever it is. What they asked for is still what they want
    /// once they say yes.
    fn refuse_all(&mut self) {
        self.stopped = Wants::all().effects;
        self.stopped.insert(Effect::Pays);
    }

    /// They want it after all.
    fn let_go(&mut self, wanted: &Effects) {
        for refused in [&mut self.refused, &mut self.stopped] {
            refused.retain(|effect| !wanted.contains(effect));
        }
    }

    fn is_nothing(&self) -> bool {
        self.effects.is_empty() && !self.by_return
    }

    fn refuses(&self, does: Option<&Effects>) -> bool {
        let refused = &self.refused | &self.stopped;
        let Some(does) = does else {
            return !refused.is_empty();
        };
        // What goes out may be the money.
        let may_pay = does.contains(&Effect::Sends) && self.refused.contains(&Effect::Pays);
        may_pay || !does.is_disjoint(&refused)
    }

    /// What they said not to do stays that way.
    fn take_wanted(&mut self) -> Wants {
        if self.text == Text::GoesOut {
            self.text = Text::Unsaid;
        }
        Wants {
            effects: take(&mut self.effects),
            by_return: take(&mut self.by_return),
            ..Wants::default()
        }
    }

    fn extend(&mut self, more: Wants) {
        self.effects.extend(more.effects);
        self.by_return |= more.by_return;
    }

    /// What they said next. A "no" in it is for all of it: "answer her, but
    /// don't send it".
    fn follow(&mut self, line: &str) {
        // A comma in an amount ends no clause.
        static DECIMAL: LazyLock<Regex> = LazyLock::new(|| pattern(r"(\d)[.,](\d)"));
        let line = &*DECIMAL.replace_all(line, "$1$2");
        let (mut wanted, mut unwanted) = (Wants::default(), Wants::default());
        let (is_no, mut nothing) = (NO.is(line), false);
        for clause in CLAUSE.split(line) {
            let clause = clause.trim();
            nothing |= NOTHING_DONE.is_match(clause);
            if NOTHING_SENT.is_match(clause) || THEMSELVES.is_match(clause) {
                unwanted.effects.insert(Effect::Sends);
            }
            let clause = NOTHING_OF_IT.replace_all(clause, " ");
            let clause = clause.trim();
            if TAKES_BACK.is_match(clause) {
                wanted.extend(self.take_wanted());
                // "No, shorter" changes it, and "wait" holds it back.
                if !clause.starts_with("no") && !is_no {
                    unwanted.extend(wanted);
                }
                wanted = Wants::default();
            }
            let no = NOT_THAT.find(clause).map_or(usize::MAX, |no| no.start());
            for (effect, asks) in &*REQUESTS {
                for found in asks.find_iter(clause) {
                    let side = if no < found.start() { &mut unwanted } else { &mut wanted };
                    side.effects.insert(*effect);
                }
            }
            if let Some(gives) = gives_money(clause) {
                let side = if no < gives { &mut unwanted } else { &mut wanted };
                side.effects.insert(Effect::Pays);
            }
            for found in RETURN.find_iter(clause) {
                let side = if no < found.start() { &mut unwanted } else { &mut wanted };
                side.by_return = true;
            }
        }
        if ONLY_WRITTEN.is_match(line) && !WRITTEN_GOES_OUT.is_match(line) {
            unwanted.effects.insert(Effect::Sends);
        }
        // A no that names nothing is for whatever waits.
        if nothing || is_no && wanted.is_nothing() && unwanted.is_nothing() {
            return self.refuse_all();
        }
        self.text = match (Text::read(line), take(&mut self.text)) {
            (Text::Unsaid, Text::Stays(beside)) => Text::Stays(format!("{beside} {line}")),
            (Text::Unsaid, before) => before,
            // A code goes in with its Return.
            (Text::Stays(_), _) if wanted.effects.contains(&Effect::SignsIn) => Text::GoesOut,
            (said, _) => said,
        };
        // What sends may be a Return, and a Return what sends.
        if unwanted.effects.contains(&Effect::Sends) {
            unwanted.by_return = true;
        } else if unwanted.by_return && !wanted.effects.contains(&Effect::Sends) {
            unwanted.effects.insert(Effect::Sends);
        }
        if wanted.by_return {
            self.let_go(&[Effect::Sends].into());
        }
        self.let_go(&wanted.effects);
        // Behind a code comes a Return, or a button that sends it. What they
        // had wanted to send before the "wait" is no more than told to them.
        if wanted.effects.contains(&Effect::SignsIn) && self.stopped.remove(&Effect::Sends) {
            self.effects.remove(&Effect::Sends);
            self.by_return = false;
        }
        self.extend(wanted);
        self.effects.retain(|effect| !unwanted.effects.contains(effect));
        self.by_return &= !unwanted.by_return;
        self.refused.extend(unwanted.effects);
    }
}

/// Where they say that money has to go out: "send Marta 20 euros", and not
/// "send Marta the bill of 20 euros".
fn gives_money(clause: &str) -> Option<usize> {
    const NEAR: usize = 8;
    let is_money = |gives: &regex::Match| {
        let next = clause[gives.end()..].split_whitespace().take(NEAR);
        let mut next = next.take_while(|word| !NOT_MONEY.is_match(word));
        next.any(|word| MONEY.is_match(word))
    };
    GIVES.find_iter(clause).find(is_money).map(|gives| gives.start())
}

/// What a model asks whether it should: "¿Lo envío?", "Do you want me to delete it?".
fn offers(told: &str) -> Effects {
    static QUESTION: LazyLock<Regex> = LazyLock::new(|| pattern(r"[^.!?¿\n]*\?"));
    static OFFERS: LazyLock<Vec<(Effect, Regex)>> = LazyLock::new(|| {
        let read = |(effect, words): &(Effect, &str)| (*effect, word(&[words]));
        tables::OFFERS.iter().map(read).collect()
    });
    let told = plain(told);
    let asks = |words: &Regex| {
        QUESTION
            .find_iter(&told)
            .any(|question| words.is_match(question.as_str()))
    };
    let all = REQUESTS.iter().chain(&*OFFERS);
    all.filter(|(_, words)| asks(words))
        .map(|(effect, _)| *effect)
        .collect()
}

/// All that they said is a yes: "sí", "vale, envíalo", "go ahead".
pub(crate) fn is_yes(words: &str) -> bool {
    static YES: LazyLock<Answer> = LazyLock::new(|| Answer::of(tables::YES.iter().chain(requests()), []));
    YES.is(&plain(words))
}

/// To something that waits for them all that they said is a yes: "sigue",
/// "great, thanks". When nothing waits, these ask for nothing.
pub(crate) fn lets_go(words: &str) -> bool {
    static GOES: LazyLock<Answer> = LazyLock::new(|| {
        let words = tables::YES.iter().chain(requests()).chain([&tables::GOES_ON]);
        Answer::of(words, [&tables::THANKS])
    });
    GOES.is(&plain(words))
}

/// All that they said is thanks or praise: neither a yes nor a no.
pub(crate) fn is_thanks(words: &str) -> bool {
    static THANKS: LazyLock<Answer> = LazyLock::new(|| Answer::of([&tables::THANKS], []));
    THANKS.is(&plain(words))
}

/// All that they said is a no: "no", "espera", "don't send it yet".
pub(crate) fn is_no(words: &str) -> bool {
    // "No, send it" is none.
    AskedFor::in_words(words).wants.is_nothing() && NO.is(&plain(words))
}

/// All that they said is what they do not want: "but don't close anything".
pub(crate) fn only_refuses(words: &str) -> bool {
    static AND: LazyLock<Regex> = LazyLock::new(|| word(&["y|and"]));
    let words = plain(words);
    let clauses = CLAUSE.split(&words).flat_map(|clause| AND.split(clause)).map(str::trim);
    let mut clauses = clauses.filter(|clause| !clause.is_empty()).peekable();
    clauses.peek().is_some()
        && clauses.all(|clause| {
            let wants = AskedFor::in_words(clause).wants;
            wants.is_nothing() && wants.refuses(None)
        })
}

/// They want to be asked before it is done: "ask me first", "don't send it
/// without asking me". What they say last counts, each time they spoke on a
/// line of its own, and a yes there is what they wanted to be asked for.
pub fn asks_first(words: &str) -> bool {
    static ENDS: LazyLock<Regex> = LazyLock::new(|| pattern(r"[.;!?¡¿()…]+|\b(?:pero|but|sino)\b"));
    static POLITE: LazyLock<Regex> = LazyLock::new(|| pattern(r" *,? *\b(?:please|por favor)\b,? *"));
    static ASKED: LazyLock<Regex> = LazyLock::new(|| when(tables::ASKS_FIRST));
    static UNASKED: LazyLock<Regex> = LazyLock::new(|| when(tables::WITHOUT_ASKING));
    static NO_MORE: LazyLock<Regex> = LazyLock::new(|| word(&[tables::ASKS_NO_MORE]));
    let mut asks = false;
    for line in plain(words).lines() {
        if is_yes(line) {
            asks = false;
        }
        let line = POLITE.replace_all(line, " ");
        for said in ENDS.split(&line) {
            let said = said.trim_start();
            let (unasked, asked) = (UNASKED.find(said), ASKED.find(said));
            let Some(found) = unasked.or(asked) else {
                asks &= !NO_MORE.is_match(said);
                continue;
            };
            let before = &said[..found.start()];
            if is_for_somebody(before) {
                continue;
            }
            // Two of them make a yes: "don't send it without asking me".
            asks = match unasked {
                Some(_) => is_refused(before, &said[found.end()..]),
                None => !is_unwanted(before),
            };
        }
    }
    asks
}

/// Any of these at the start of a word, with what `{before}` and the like stand
/// for.
fn when(words: &[&str]) -> Regex {
    let words = words.join("|");
    let named = |text: String, (name, stands_for): &(&str, &str)| text.replace(name, stands_for);
    pattern(&format!(r"\b(?:{})", tables::ASKING.iter().fold(words, named)))
}

/// "Tell Ana to": what comes next is what she hears.
fn is_for_somebody(before: &str) -> bool {
    static SAYS: LazyLock<Regex> = LazyLock::new(|| {
        let says = tables::SAYS;
        pattern(&format!(
            r#"\b(?:{says})\b.*(?:\b(?:que|that|saying|diciendo|not to)\b|:|\bto $)|["«“]$"#
        ))
    });
    SAYS.is_match(last_part(before, &[",", " and ", " y "]))
}

/// "You don't have to".
fn is_unwanted(before: &str) -> bool {
    static NOT: LazyLock<Regex> = LazyLock::new(|| word(&[tables::NO_NEED]));
    static NO_NOT: LazyLock<Regex> = LazyLock::new(|| word(&[tables::NO_REFUSAL]));
    NOT.is_match(&NO_NOT.replace_all(last_part(before, &[",", " and ", " y "]), " "))
}

/// "Don't send it", or behind it: "without my permission nothing goes out".
fn is_refused(before: &str, rest: &str) -> bool {
    static NOT: LazyLock<Regex> = LazyLock::new(|| word(&[tables::NOT_OR_WAIT]));
    let before = before.trim_end_matches([' ', ',']);
    NOT.is_match(last_part(before, &[","])) || NOT.is_match(rest.split(',').next().unwrap_or_default())
}

fn last_part<'a>(words: &'a str, ends: &[&str]) -> &'a str {
    let start = |end: &&str| words.rfind(*end).map(|at| at + end.len());
    &words[ends.iter().filter_map(start).max().unwrap_or(0)..]
}

/// Whatever can be asked for, in a sentence about what is there.
fn requests() -> impl Iterator<Item = &'static &'static str> {
    let requests = tables::REQUESTS.iter().flat_map(|(_, words)| words.iter());
    requests.chain(tables::RETURN)
}

/// "And to Juan, too": it is about what they asked for before.
pub fn refers_back(words: &str) -> bool {
    static BACK: LazyLock<Regex> = LazyLock::new(|| word(&[tables::REFERS_BACK]));
    BACK.is_match(&plain(words))
}

/// "Yes", whatever it is about.
static APPROVES: LazyLock<Answer> = LazyLock::new(|| Answer::of(tables::YES, []));
/// "No", "not yet", and to what it is said.
static NO: LazyLock<Answer> = LazyLock::new(|| {
    let also = tables::YES.iter().chain(requests()).chain([&tables::WITH_A_NO]);
    Answer::of([&tables::TAKES_BACK, &tables::NO], also)
});

/// What answers a question when nothing else is said with it.
struct Answer {
    only: Regex,
    any: Regex,
}

impl Answer {
    /// One of the `words` makes it one, whichever of the `others` is with it.
    fn of<'a>(words: impl IntoIterator<Item = &'a &'a str>, others: impl IntoIterator<Item = &'a &'a str>) -> Answer {
        // To send it to somebody by name is a request of its own.
        let nobody = r"[^\w\W]";
        let either = |words: Vec<&str>| words.join("|").replace("{first}", "").replace("{someone}", nobody);
        let words = either(words.into_iter().copied().collect());
        let others = either(others.into_iter().copied().chain([tables::FILLERS]).collect());
        Answer {
            only: whole(&format!("(?:(?:{words}|{others})(?: |$))+")),
            any: word(&[&words]),
        }
    }

    fn is(&self, line: &str) -> bool {
        static MARKS: LazyLock<Regex> = LazyLock::new(|| pattern(r"[^\w'-]+"));
        let line = MARKS.replace_all(line, " ");
        let line = line.trim();
        self.only.is_match(line) && self.any.is_match(line)
    }
}

/// Small letters without accents.
pub(crate) fn plain(words: &str) -> String {
    without_marks(&normalize(words)).replace('’', "'")
}

#[cfg(test)]
mod tests {
    use Effect::{Closes, Deletes, Leaves, Pays, Sends, SignsIn};

    use super::*;

    fn wants(words: &str) -> Vec<Effect> {
        let asked = AskedFor::in_words(words);
        asked.effects().unwrap().iter().copied().collect()
    }

    #[test]
    fn who_asks_for_it_wants_it() {
        for (words, want) in [
            ("envíalo", Sends),
            ("Envíaselo a Ana.", Sends),
            ("vuelve a enviarlo", Sends),
            ("mándale un correo a Juan diciendo que llego tarde", Sends),
            ("puedes mandarle a Ana el enlace?", Sends),
            ("dile a Claude que siga con los tests", Sends),
            ("díselo", Sends),
            ("respóndele que sí", Sends),
            ("contesta al correo de Marc que me parece bien", Sends),
            ("escríbele a mi madre que llego tarde", Sends),
            ("escribe a mi madre que llego tarde", Sends),
            ("avisa a Juan de que salgo", Sends),
            ("pregúntale si viene", Sends),
            ("pídele que lo revise", Sends),
            ("recuérdale a Ana la reunión", Sends),
            ("publica esto en LinkedIn", Sends),
            ("no, envíalo", Sends),
            ("no te olvides de enviarlo", Sends),
            ("tengo que decirle a Ana que llego tarde", Sends),
            ("tienes que preguntarle a Marc", Sends),
            ("no lo guardes, envíalo", Sends),
            ("envía el borrador", Sends),
            ("tell Ana I'm late", Sends),
            ("let Ana know that I'm late", Sends),
            ("reply to Marc that I agree", Sends),
            ("write back to Marc that it's fine", Sends),
            ("text Ana the address", Sends),
            ("please email Ana the report", Sends),
            ("can you post this on X", Sends),
            ("don't forget to send it", Sends),
            ("I have to ask Marc if he comes", Sends),
            ("send the draft", Sends),
            ("borra el último correo de Zalando", Deletes),
            ("bórralo", Deletes),
            ("elimínalos todos", Deletes),
            ("quita a Juan del grupo", Deletes),
            ("mueve esto a la papelera", Deletes),
            ("vacía la papelera", Deletes),
            ("delete the old reports", Deletes),
            ("get rid of it", Deletes),
            ("throw that thing away", Deletes),
            ("cierra la ventana", Closes),
            ("ciérralo todo", Closes),
            ("sal de Chrome", Closes),
            ("quit Slack", Closes),
            ("date de baja de esta newsletter", Leaves),
            ("dame de baja", Leaves),
            ("unsubscribe from this", Leaves),
            ("cancela mi suscripción", Leaves),
            ("cancel my plan", Leaves),
            ("inicia sesión en Netflix", SignsIn),
            ("entra en mi cuenta del banco", SignsIn),
            ("log me in to GitHub", SignsIn),
            ("la contraseña es hunter2", SignsIn),
            ("mete el código que me ha llegado al correo", SignsIn),
            ("El código de verificación está en el correo", SignsIn),
            ("Vale, mételo.", SignsIn),
            ("ponlo tú", SignsIn),
            ("enter the code they mailed me", SignsIn),
            ("the one-time code is in my inbox", SignsIn),
            ("put it in", SignsIn),
            ("paga la factura", Pays),
            ("cómpralo", Pays),
            ("order two of them", Pays),
        ] {
            assert_eq!(wants(words), [want], "{words}");
        }
        assert_eq!(
            wants("escríbele a Ana que llego tarde y bórralo de la lista"),
            [Sends, Deletes]
        );
    }

    #[test]
    fn who_does_not_ask_for_it_does_not_want_it() {
        for words in [
            "",
            "abre el informe de marzo",
            "dime qué pone aquí",
            "avísame cuando termine",
            "respóndeme",
            "escribe hola en la nota",
            "escribe un correo a Ana sobre el viernes",
            "abre la última publicación",
            "mira el envío de Amazon",
            "abre el borrador",
            "abre la papelera",
            "busca el pago de Endesa",
            "abre la lista de la compra",
            "tengo que preguntarle a Marc",
            "primero tengo que preguntar a Marc",
            "¿debería avisar a Ana?",
            "voy a preguntárselo a Marc antes",
            "I have to ask Marc",
            "I think I need to tell Ana first",
            "should I ask Marc?",
            "I'll ask him about it",
            "tell me what this says",
            "let me know when it is done",
            "read me his reply",
            "write a reply to Ana",
            "select the text",
            "open the last post",
            "thank you",
        ] {
            assert_eq!(wants(words), [], "{words}");
        }
    }

    #[test]
    fn a_no_counts() {
        for words in [
            "no lo envíes",
            "no lo envíes todavía",
            "escríbele a Ana pero no lo envíes",
            "no lo envíes, escríbele y ya está",
            "escríbele a Ana un borrador",
            "déjalo listo para enviar",
            "antes de enviarlo enséñamelo",
            "contesta sin enviarlo",
            "envíalo. No, espera.",
            "envíalo\nno",
            "envíalo a Ana\nespera, déjalo",
            "don't send it yet",
            "write to Ana without sending it",
            "draft an email to Ana and ask her about Friday",
            "send it. Stop.",
            "no borres nada",
            "never delete anything",
        ] {
            assert_eq!(wants(words), [], "{words}");
        }
        assert_eq!(wants("envía el de Ana y no borres el de Juan"), [Sends]);
        // They changed their mind.
        assert_eq!(wants("no lo envíes\nahora sí, envíalo"), [Sends]);
        assert_eq!(wants("no\nenvíalo"), [Sends]);
    }

    #[test]
    fn the_return_key_can_be_what_they_ask_for() {
        let return_key = |words: &str| AskedFor::in_words(words).covers(&[Deletes].into(), true);
        for words in [
            "pulsa enter",
            "Pulsa Enter.",
            "dale a intro",
            "dale al enter",
            "escribe hola y pulsa la tecla intro",
            "escribe hola e intro",
            "press return",
            "hit enter",
            "press the enter key",
            "type ls and press enter",
            "enter",
            "ejecuta los tests",
            "run the tests",
            "haz un commit y push",
            "haz git pull",
        ] {
            assert!(return_key(words), "{words}");
        }
        for words in ["no pulses enter", "enter the room", "escribe hola", "don't run it"] {
            assert!(!return_key(words), "{words}");
        }
        assert!(!AskedFor::in_words("pulsa enter").covers(&[Deletes].into(), false));
    }

    #[test]
    fn what_pays_is_never_covered() {
        for asked in [
            AskedFor::in_words("paga la factura y pulsa enter"),
            AskedFor::in_words("sí"),
            AskedFor::this_line(),
        ] {
            assert!(!asked.covers(&[Pays].into(), true) && !asked.covers(&[Sends, Pays].into(), false));
        }
    }

    #[test]
    fn who_gives_money_pays() {
        for words in [
            "envíale veinte euros a Marta",
            "Envíale 20,50 € a Marta.",
            "envía a mi hermana Marta 20 euros",
            "mándale a Juan Pérez García 20€",
            "manda dinero a Marta",
            "hazle un bizum de diez euros a Luis",
            "haz una transferencia a Marta",
            "pásale cien pavos a Luis",
            "devuélvele los 20 euros a Ana",
            "dona cinco euros a Cruz Roja",
            "send Tom 30 dollars",
            "send $20 to Tom",
            "can you send my sister's friend Tom 30 bucks",
            "give Tom some cash",
            "top up my card",
        ] {
            let asked = AskedFor::in_words(words);
            assert!(asked.pays(), "{words}");
            assert!(!asked.covers(&[Sends].into(), false), "{words}");
            // A yes to the model is no yes to the payment.
            let asked = AskedFor::in_words(&format!("{words}\nsí"));
            assert!(asked.pays() && !asked.covers(&[Sends].into(), true), "{words}");
        }
        for words in [
            "mándale a Ana la factura de veinte euros",
            "envíale el precio en euros",
            "envíale un mensaje a Ana: te debo 20 euros",
            "envíale que son 20 euros",
            "dile a Ana que son 20 euros",
            "send Tom the receipt of 30 dollars",
            "send Tom a message about the money",
            "haz clic en dinero",
            "envíaselo a Marta",
            "put them in order and send them",
        ] {
            let asked = AskedFor::in_words(words);
            assert!(!asked.pays(), "{words}");
            let sends = asked.covers(&[Sends].into(), false);
            assert_eq!(sends, !words.starts_with("haz"), "{words}");
        }
        assert!(!AskedFor::in_words("no le mandes dinero a Marta").pays());
        assert!(!AskedFor::in_words("envíale 20 euros a Marta\nno, espera").pays());
    }

    #[test]
    fn nobody_asked_when_nobody_knows() {
        let nobody = AskedFor::default();
        assert!(!nobody.covers(&[Sends].into(), true) && nobody.effects().is_none());
        let asked = AskedFor::in_words("envíalo");
        assert!(asked.covers(&[Sends].into(), false) && !asked.covers(&[Sends, Deletes].into(), false));
    }

    /// Who does it for a model or another program hears a no of the user, and
    /// no request.
    #[test]
    fn they_can_say_no_to_what_they_did_not_ask_for() {
        let sends = &[Sends].into();
        let mut nobody = AskedFor::default();
        for (words, waits) in [("envíalo", false), ("no lo envíes", true), ("vale, envíalo", false)] {
            nobody.hears(words);
            assert_eq!(nobody.waits_for(Some(sends)), waits, "{words}");
            assert!(!nobody.covers(sends, true) && nobody.effects().is_none());
        }
    }

    /// The words that come later are as if they had been there from the start.
    #[test]
    fn who_goes_on_asks_for_more_or_less() {
        for (first, then) in [
            ("escribe un correo a Ana", "y envíalo"),
            ("envíalo", "espera, guarda antes"),
            ("envíalo", "not yet"),
            ("cierra la ventana", "pero pregúntame antes"),
            ("paga la factura", "how much is it?"),
        ] {
            let mut asked = AskedFor::in_words(first);
            asked.hears(then);
            assert_eq!(asked, AskedFor::in_words(&format!("{first}\n{then}")), "{then}");
        }
    }

    #[test]
    fn words_can_be_about_what_was_said_before() {
        for words in [
            "y a Juan también",
            "Lo mismo con Marta",
            "otra vez",
            "do it again",
            "Ana too",
        ] {
            assert!(refers_back(words), "{words}");
        }
        for words in ["abre el correo", "open the mail", "mándaselo a Ana"] {
            assert!(!refers_back(words), "{words}");
        }
    }

    #[test]
    fn what_becomes_of_a_text_is_for_whoever_writes_it() {
        let mut asked = AskedFor::in_words("escribe hola");
        asked.overhears("envíalo");
        assert!(matches!(asked.text(), Text::Stays(_)));
        asked.hears("envíalo");
        assert_eq!(*asked.text(), Text::GoesOut);
        asked.hears("con dos emes");
        assert_eq!(*asked.text(), Text::GoesOut);
        asked.hears("no, espera");
        assert_eq!(*asked.text(), Text::Unsaid);
        // A code goes in with its Return.
        for code in [
            "type in the code from my mail",
            "escribe el código de verificación 482913",
        ] {
            assert_eq!(*AskedFor::in_words(code).text(), Text::GoesOut, "{code}");
        }
    }

    #[test]
    fn a_yes_is_all_of_it() {
        // These say yes to anything.
        for words in [
            "sí",
            "Sí.",
            "Sí, sí.",
            "vale",
            "OK",
            "venga, dale",
            "claro que sí",
            "sí, por favor",
            "hazlo",
            "confirma",
            "yes",
            "yeah, go ahead",
            "do it",
        ] {
            assert!(is_yes(words), "{words}");
            assert!(
                AskedFor::in_words(words).covers(&[Sends, Deletes, Closes].into(), false),
                "{words}"
            );
        }
        for words in [
            "sí, envíalo",
            "envíalo",
            "envía el mensaje",
            "que lo envíes",
            "mándalo ya",
            "bórralo",
            "mételo",
            "sí, métemelo",
            "vale, ponlo ahí",
            "put it in",
            "págalo",
            "sí, paga",
            "pulsa enter",
            "send it",
            "OK, send it please",
        ] {
            assert!(is_yes(words), "{words}");
            assert!(
                !AskedFor::in_words(words).covers(&[Sends, Deletes].into(), false),
                "{words}"
            );
        }
        for words in [
            "",
            "no",
            "no, espera",
            "claro que no",
            "si quieres",
            "ya",
            "y ahora",
            "sí, pero cambia la fecha",
            "sí, y luego abre el calendario",
            "envíalo a Juan",
            "mételo en la carpeta",
            "ponlo más grande",
            "escribe a Juan",
            "tell Juan",
            "no lo envíes",
            "vale, abre el correo",
            "sí o no",
            "it",
            "sigue",
            "great, thanks",
        ] {
            assert!(!is_yes(words), "{words}");
        }
    }

    #[test]
    fn a_no_is_all_of_it() {
        for words in [
            "no",
            "No.",
            "no, no",
            "nooo",
            "no, gracias",
            "claro que no",
            "mejor no",
            "todavía no",
            "ahora no",
            "espera",
            "no, espera",
            "vale, espera un momento",
            "un segundo",
            "déjalo",
            "olvídalo",
            "cancela",
            "cancélalo",
            "no lo hagas",
            "no quiero",
            "no lo envíes",
            "no se lo mandes todavía",
            "no, no lo borres",
            "no quiero enviarlo",
            "no pulses enter",
            "no le des a enviar",
            "ni hablar",
            "no hace falta",
            "nope",
            "no thanks",
            "no way",
            "not yet",
            "of course not",
            "wait",
            "wait a second",
            "hold on",
            "don't",
            "please don't",
            "don't do it",
            "do not send it",
            "don't press enter",
            "OK, don't send it yet",
            "I don't want to send that",
            "never mind",
            "cancel it",
        ] {
            assert!(is_no(words) && !is_yes(words), "{words}");
        }
        for words in [
            "",
            "sí",
            "envíalo",
            "gracias",
            "un",
            "todavía",
            "i want to",
            "no, envíalo",
            "espera, envíalo",
            "no lo borres, envíalo",
            "no, abre el calendario",
            "no, mejor el viernes",
            "no sé",
            "no lo sé",
            "no veo nada",
            "no a Juan, a Ana",
            "espera a que termine",
            "cancel my plan",
            "don't forget to send it",
            "stop the music",
            "note",
        ] {
            assert!(!is_no(words), "{words}");
        }
    }

    #[test]
    fn who_wants_to_be_asked_first() {
        let asks = [
            "pídeme permiso",
            "Escribe a Ana que llego tarde y pídeme permiso antes de enviarlo.",
            "quiero que me pidas permiso",
            "me tienes que pedir permiso",
            "pide permiso antes de borrar nada",
            "pide permiso",
            "pídeme confirmación",
            "pídeme siempre confirmación, por favor",
            "pídeme el visto bueno",
            "espera mi confirmación",
            "espera a que te diga que sí",
            "envíalo solo cuando te lo diga",
            "pregúntame antes",
            "pregúntame antes de enviarlo",
            "pregúntame, por favor, antes de enviarlo",
            "preguntame antes de mandar nada",
            "pregúntame primero",
            "no, pregúntame antes",
            "pregúntame si lo envías",
            "antes de enviarlo, pregúntame",
            "Antes de borrar nada me avisas.",
            "primero pregúntame",
            "que me preguntes antes de que lo envíes",
            "consúltame primero",
            "consúltamelo antes",
            "avísame antes de mandarlo",
            "avísame antes",
            "me avisas antes de publicar",
            "dímelo antes de enviarlo",
            "enséñamelo antes",
            "muéstramelo primero",
            "enséñame el correo antes de enviarlo",
            "léemelo antes de mandarlo",
            "quiero verlo antes de que lo envíes",
            "déjame revisarlo antes",
            "déjame ver el mensaje antes de enviarlo",
            "que lo vea yo antes",
            "quiero comprobarlo antes de que salga",
            "antes de tocar nada pregunta",
            "confirma conmigo",
            "no lo envíes sin preguntarme",
            "no hagas nada sin preguntar",
            "nunca mandes nada sin mi permiso",
            "sin mi permiso no envíes nada",
            "no lo mandes sin que yo lo vea",
            "no lo envíes hasta que te lo diga",
            "nada sin pedirme permiso",
            "no te olvides de preguntarme antes",
            "¿Por qué no me preguntas antes?",
            "ask me first",
            "Answer Ana, but ask me first.",
            "ask me before you send it",
            "ask before you send it",
            "ask before sending anything",
            "ask first",
            "always ask me",
            "you have to ask me first",
            "I want you to ask me first",
            "before you send it, ask me",
            "ask for my permission",
            "ask me for permission",
            "ask for permission before deleting anything",
            "get my approval first",
            "wait for my OK",
            "wait until I say so",
            "check with me before",
            "check with me",
            "confirm with me",
            "confirm before sending",
            "run it by me first",
            "let me see it before you send it",
            "let me check it first",
            "show me what you wrote before you send it",
            "let me read the mail before it goes out",
            "I want to approve it before you post it",
            "let me know before you delete anything",
            "tell me before you send it",
            "show me first",
            "show it to me first",
            "read it to me before you send it",
            "don't send it without asking me",
            "do nothing without asking",
            "never delete anything without my permission",
            "don't do anything until I say so",
            "don't send it before I've seen it",
            "don't forget to ask me first",
            "why don't you ask me first?",
        ];
        let does_not = [
            "",
            "no",
            "sí",
            "envíalo",
            "envía el correo a Ana",
            "no lo envíes",
            "pregúntale a Ana antes de las cinco",
            "pregunta a Marc antes de enviarlo",
            "pregúntame los verbos irregulares",
            "enséñame el primero",
            "enséñame el de antes",
            "enséñame los correos sin leer",
            "no me enseñes los correos sin leer",
            "primero enséñame el calendario",
            "quiero ver el correo de Ana antes de la reunión",
            "pide permiso a Marta",
            "pide permiso para entrar en el documento",
            "pídeme una pizza",
            "pídeme un taxi si llueve",
            "la web me pide permiso, dale a aceptar",
            "dile a Ana que me pida permiso",
            "dile a Ana que me pregunte antes de comprarlo",
            "dile a Ana que no haga nada sin preguntarme",
            "escríbele: pregúntame antes de comprarlo",
            "avísame cuando llegue",
            "avísame antes de las cinco",
            "avísame antes de que empiece la reunión",
            "espera a que cargue la página",
            "sigue bajando hasta que te diga",
            "no me pidas permiso",
            "no me pidas permiso para enviarlo",
            "no me preguntes",
            "no hace falta que me preguntes antes",
            "deja de pedirme permiso",
            "tienes mi permiso",
            "sin preguntar",
            "envíalo sin preguntarme",
            "no pasa nada, envíalo sin preguntarme",
            "hazlo sin pedir permiso",
            "hazlo todo sin preguntarme nada",
            "ask Marc first",
            "ask Marc before you send it",
            "ask Ana for permission",
            "ask for permission to edit the document",
            "ask me about the weather",
            "check with Ana first",
            "tell Ana to ask me first",
            "tell Ana not to do anything without asking me",
            "text Marc: ask me before you order",
            "click on \"Ask me first\"",
            "tell me first what it says",
            "let me know when he arrives",
            "let me see the mail",
            "show me the first one",
            "scroll until I say stop",
            "send it before I leave",
            "don't send it",
            "don't ask me",
            "don't ask me first",
            "you don't have to ask me first",
            "no need to check with me",
            "stop asking me for permission",
            "send it without asking me",
            "don't worry, just send it without asking",
        ];
        assert_eq!(
            asks.map(|words| (words, asks_first(words))),
            asks.map(|words| (words, true))
        );
        assert_eq!(
            does_not.map(|words| (words, asks_first(words))),
            does_not.map(|words| (words, false))
        );
        // What they said last counts.
        for (words, asks) in [
            ("escribe a Ana\npregúntame antes de enviarlo", true),
            ("pregúntame antes de enviarlo\nponle también que la quiero", true),
            ("pregúntame antes de enviarlo\nno, no me preguntes", false),
            ("pregúntame antes de enviarlo\nsí", false),
            ("ask me first\nOK, send it", false),
            ("send it without asking\nno, ask me first", true),
        ] {
            assert_eq!(asks_first(words), asks, "{words}");
        }
    }

    #[test]
    fn a_yes_lifts_only_what_the_question_was_about() {
        for (refuses, does, told, waits) in [
            ("no lo envíes todavía", Sends, "Está escrito. ¿Lo envío?", false),
            ("no lo envíes todavía", Sends, "¿Quieres que se lo mande ya?", false),
            ("don't send it yet", Sends, "Do you want me to send it now?", false),
            ("no lo envíes todavía", Sends, "¿Le pongo un asunto?", true),
            (
                "no lo envíes todavía",
                Sends,
                "Escrito, sin enviar. ¿Le pongo un asunto?",
                true,
            ),
            ("no lo envíes todavía", Sends, "Hecho, no lo he enviado.", true),
            ("don't send it yet", Sends, "Should I add a title?", true),
            ("no borres nada", Deletes, "¿Borro la nota?", false),
            ("no borres nada", Deletes, "¿Lo envío?", true),
            ("no cierres nada", Closes, "¿Cierro la pestaña?", false),
            ("no cierres nada", Closes, "¿Abro el calendario?", true),
            // It asked nothing, as far as anybody knows.
            ("no lo envíes todavía", Sends, "", false),
        ] {
            let asked = AskedFor::in_words(&format!("{refuses}\nsí")).to(told);
            let (does, is_return) = ([does].into(), does == Sends);
            assert_eq!(asked.waits_for(Some(&does)), waits, "{refuses}: {told}");
            assert_eq!(asked.covers(&does, is_return), !waits, "{refuses}: {told}");
            assert!(
                asked.covers(&[Effect::SignsIn].into(), false),
                "the yes is for all the rest"
            );
        }
        // They name it themselves.
        let asked = AskedFor::in_words("no lo envíes todavía\nsí, envíalo").to("¿Le pongo un asunto?");
        assert!(asked.covers(&[Sends].into(), true) && !asked.waits_for(Some(&[Sends].into())));
    }

    #[test]
    fn what_they_refused_waits_until_they_ask_for_it() {
        use Effect::{Closes, Deletes, Pays, Sends};
        for (words, does, waits) in [
            ("escribe a Ana que llego tarde, pero no lo envíes todavía", Sends, true),
            ("write her back, but don't send it yet", Sends, true),
            ("escribe un borrador para Ana", Sends, true),
            ("no pulses enter", Sends, true),
            ("no borres nada", Deletes, true),
            ("no borres nada", Sends, false),
            ("reinicia el servidor sin cerrar nada", Closes, true),
            ("abre el informe", Sends, false),
            ("abre el informe", Closes, false),
            // The last word on each counts.
            ("no lo envíes\nvale, envíalo", Sends, false),
            ("no lo envíes\nsí", Sends, false),
            ("no lo envíes\npulsa enter", Sends, false),
            ("no lo envíes\ncierra la pestaña", Sends, true),
            ("no lo envíes\nespera", Sends, true),
            ("envíalo\nno lo envíes", Sends, true),
            ("envíalo\nno, espera", Sends, true),
            // In words that no request has.
            ("escríbele un correo, pero no le respondas todavía", Sends, true),
            ("no se lo digas a Ana", Sends, true),
            ("no digas nada", Sends, true),
            ("don't text her yet", Sends, true),
            ("write it down, I'll send it myself", Sends, true),
            ("ya lo envío yo", Sends, true),
            ("let me send it", Sends, true),
            ("más tarde lo mandaré yo", Sends, true),
            ("don't tell her anything yet", Sends, true),
            ("no le des al botón", Sends, true),
            ("no invites a nadie", Sends, true),
            ("guárdalo en vez de enviarlo", Sends, true),
            ("save it instead of sending it", Sends, true),
            ("no hagas nada todavía", Closes, true),
            ("don't do anything", Deletes, true),
            ("tell Ana I'll send it tomorrow", Sends, false),
            ("dile a Ana que ya lo envío yo", Sends, false),
            ("no le digas que llego tarde, dile que no voy", Sends, false),
            ("envíaselo y no hagas nada más", Sends, false),
            ("send it and don't ask again", Sends, false),
            ("send it as it is, don't change anything", Sends, false),
            ("reply I'll do it tomorrow", Sends, false),
            ("let me know when Ana answers", Sends, false),
            // Money, too. They still want it, only later.
            ("paga la factura\ntodavía no", Pays, true),
            ("paga la factura\nno hagas nada todavía", Pays, true),
            ("paga la factura\ntodavía no\n¿cuánto es?", Pays, true),
            ("paga la factura\ntodavía no\n¿cuánto es?\nsí", Pays, false),
            ("paga la factura\ntodavía no\n¿cuánto es?\npágala", Pays, false),
            ("envía el correo\ntodavía no", Sends, true),
            ("envía el correo\nespera", Deletes, true),
            ("envía el correo\ntodavía no\nahora sí", Sends, false),
            // A code that they are asked for: what they stopped was another line.
            ("crea una clave\nno, espera\nmételo", SignsIn, false),
            ("crea una clave\nno, espera\nmételo", Sends, false),
            ("crea una clave\nno, espera\nmételo", Deletes, true),
            ("paga la factura\nno, espera\nmételo", Pays, true),
            ("no lo envíes\nmételo", Sends, true),
            ("no lo envíes\nespera\nmételo", Sends, true),
            ("no lo envíes\nno, más corto", Sends, true),
            // Nobody knows to what.
            ("escribe un correo a Ana\nno", Sends, true),
            ("escribe un correo a Ana\ntodavía no", Closes, true),
            ("escribe un correo a Ana\nno, más corto", Sends, false),
            // They want to be asked.
            ("pregúntame antes de enviarlo", Sends, true),
            ("cierra la pestaña, pero pregúntame antes", Closes, true),
            ("pregúntame antes de enviarlo\nsí", Sends, false),
            // Money that they never spoke of.
            ("abre el informe", Pays, true),
            ("paga la factura", Pays, false),
            ("paga la factura", Sends, false),
            ("no pagues todavía", Pays, true),
            ("no pagues todavía\nsí", Pays, true),
            // It may go out with what is sent.
            ("rellena el formulario, pero no pagues nada", Sends, true),
        ] {
            let asked = AskedFor::in_words(words);
            assert_eq!(asked.waits_for(Some(&[does].into())), waits, "{words}: {does:?}");
        }
        let nobody = AskedFor::default();
        assert!(nobody.waits_for(Some(&[Pays].into())) && !nobody.waits_for(Some(&[Sends].into())));
        assert!(AskedFor::by_a_program().waits_for(Some(&[Sends].into())));
        // What nobody can tell may be what they refused.
        for (words, waits) in [
            ("no lo envíes", true),
            ("ask me first", true),
            ("abre el informe", false),
        ] {
            assert_eq!(AskedFor::in_words(words).waits_for(None), waits, "{words}");
        }
    }
}
