//! What the deny rules look for.
//!
//! The patterns are put together from named parts, and spaces in them mean
//! nothing. A quantifier with a `+` after it gives nothing back: without it a
//! line of a thousand repeats would be tried in every way it can be split.

use std::sync::LazyLock;

use fancy_regex::Regex;
use freefall_text::pattern::{Flags, compile};

use crate::reading::INVISIBLE;

const FLAGS: Flags = Flags {
    ignore_case: true,
    multiline: false,
    verbose: true,
    dotall: false,
};
/// `$` ends every line of a shell text.
const BY_LINE: Flags = Flags {
    multiline: true,
    ..FLAGS
};

const FETCH: &str = r"\b(?:curl|wget)\b";
const SHELL_NAME: &str = "(?:(?:ba|z|da|k|a|c|tc|mk|ya)?sh|fish)";
const INTERPRETER: &str = r"(?:python[0-9.]*|perl[0-9.]*|ruby|node(?:js)?|php[0-9.]*|osascript)\b";
const POWERSHELL: &str = r"(?:pwsh|powershell)(?:\.exe)?\b";
/// Runs the program named after it.
const WRAPPER: &str = r"(?:env|command|exec|nohup|xargs|busybox|nice|setsid|time|stdbuf|timeout|sudo|doas|caffeinate
    |unbuffer|arch|ionice|chrt|flock)\b";
const FOLDER: &str = r"(?:[^\s|;&()<>`]*/)?";
/// `|`, `|&` or `>(`, and what may open a group after it. No `||`, and not
/// the empty cell of a table (`| |`).
const PIPE: &str = r"(?:(?<!\|)(?<!\|\s)\|(?!\|)&?|>\()\s*+(?:[({]\s*+)*+";
/// `$(`, `<(`, and `=(` where it is not the value of a variable.
const PARENTHESIS: &str = r"(?:\$\(|<\(|(?<![\w\]])=\()";
/// The names of what comes through a pipe.
const STDIN: &str = r"(?:-|/dev/stdin|/dev/fd/0|/proc/self/fd/0)(?=\s|$|[;&|)])";
/// No more arguments: the command ends here or its output goes to a file. A
/// `>=` is a version in a list of requirements.
const NO_MORE: &str = r"(?=\s*+(?:[;&|)#\r\n]|[0-9]*+>(?!=)|$))";

/// Shell text that destroys data, takes root or runs what it fetched.
pub(super) static SHELL: LazyLock<Regex> = LazyLock::new(|| {
    // Not past another fetch, which is found by itself.
    let rest = format!(r"(?:(?!{FETCH})[^\r\n])*?");
    let wrapped = format!(r"(?:{FOLDER}{WRAPPER}[^|;&()\r\n]*?\s)?");
    let substitution = format!("(?:{PARENTHESIS}|`)");
    let fetched = format!("{substitution}[^)`]*?{FETCH}");

    // `curl x | sh`: also in quotes, as `$SHELL`, as what `$(which sh)`
    // finds, or as a name that only the disk completes (`/bin/s?`).
    let into_a_shell = format!(
        r#"{FETCH}{rest}{PIPE}(?:
            {wrapped}(?:
                {FOLDER}{SHELL_NAME}\b
              | ["']?\$\{{?SHELL\b
              | (?:source|\.)\s++{STDIN}
              | "[^"\r\n]*/{SHELL_NAME}\b"
              | '[^'\r\n]*/{SHELL_NAME}\b'
              | (?:`|\$\()[^`)|;&\r\n]*?\b{SHELL_NAME}\b
            )
          | (?:{FOLDER}{WRAPPER}(?:\s++(?:-[^\s]++|[0-9.]++|(?!-)[^\s/|;&()]*+/[^\s]*+))*\s++)?
            {FOLDER}[\w.-]*+(?:[?*]|\[[^\]\s/]++\])[\w.?*\[\]-]*+(?=\s|$|[;&|)])
        )"#
    );
    // `sh -c "$(curl x)"`, `eval`, `source` and `.`. A substitution before
    // that one is passed whole.
    let runs = format!(r"(?:\b{SHELL_NAME}\b|\beval\b|\bsource\b|(?:^|(?<=[\s;&|(]))\.(?=\s))");
    let by_a_shell =
        format!(r"{runs}(?:(?!{substitution}|{runs})[^;&|\r\n]|{PARENTHESIS}[^)]*+\)|`[^`]*+`)*?{fetched}");
    // `curl x | python3 -`, but not `| python3 parse.py`: there the program
    // is the file, and what was fetched is only read by it.
    let into_an_interpreter = format!(
        r"{FETCH}\s++[^|\s]{rest}{PIPE}{wrapped}{FOLDER}(?:
            {INTERPRETER}(?:\s++(?:-(?![a-z0-9]*[cemrp])[a-z0-9]++|--(?!eval|print|command)[\w-]++))*+
            (?:(?:\s++--)?\s++{STDIN}|{NO_MORE})
          | {POWERSHELL}(?:
                \s++-(?!(?:c|command|commandwithargs|cwa|e|ec|encodedcommand|f|file)\b)\w++
                (?:\s++(?!-)[^\s;&|()<>]++)?
            )*+
            (?:\s++(?:-(?:c|command|f|file)\s++)?{STDIN}|{NO_MORE})
        )"
    );
    // `python3 -c "$(curl x)"`, `python3 <(curl x)`.
    let by_an_interpreter = format!(
        r#"(?<!-)\b(?:{INTERPRETER}|{POWERSHELL})(?:\s++-[\w-]++)*+(?:\s++-(?=\s))?
        (?:\s*+(?:<<<|<)\s*+|\s++)["']?{fetched}"#
    );
    let pattern = format!(
        r"rm\s+-[a-z]*r[a-z]*f
        | rm\s+-[a-z]*f[a-z]*r
        | \bsudo\b
        | \bmkfs\b
        | \bdd\s+if=
        | :\(\)\s*\{{
        | {into_a_shell}
        | {by_a_shell}
        | {into_an_interpreter}
        | {by_an_interpreter}
        | \bdiskutil\s+erase
        | csrutil\s+disable"
    );
    compile(&pattern, BY_LINE)
});

/// A switch of PowerShell that takes a value: `-ExecutionPolicy`, `-ep`.
const TAKES_VALUE: &str = r"(?:ep|ex\w*+|w\w*+|v\w*+|o\w*+|if|inp\w*+|psc\w*+|config\w*+|custom\w*+|settings\w*+)";
const QUOTED: &str = r#""[^"\r\n]*+"|'[^'\r\n]*+'"#;
const VALUE: &str = r#"[^\s;&|()<>"'/-][^\s;&|()<>"']*+"#;
const START: &str = "(?:start-process|saps|start)";
/// Commands that delete, format, stop the computer or run a text.
const DANGEROUS: &str = "del|erase|rd|rmdir|deltree|diskpart|shutdown|taskkill|bcdedit|remove-item|ri|rm|clear-disk
    |initialize-disk|format-volume|remove-partition|remove-volume|stop-computer|restart-computer|stop-process
    |invoke-expression|iex";
/// The folder before a command, from a drive or a variable on.
const WINDOWS_FOLDER: &str = r#"@?(?:(?:[a-z]:|\$env:\w++|\$\{env:\w++\})?[^\s;&|(){}<>'":]*[\\/])?"#;

/// What never runs, once it stands where a command does.
fn windows_command() -> String {
    format!(
        r#"(?:{DANGEROUS}|cipher\s+/w)(?:\.exe)?(?=[\s/;"']|$)
        | (?:invoke-expression|iex)\s*+\(
        | \[scriptblock\]::create\s*+\(
        | format(?:\.com|\.exe)?\s+(?:[a-z]:|/)
        | sc(?:\.exe)?\s+delete\b
        | reg(?:\.exe)?\s+(?:delete|import|restore)\b
        | vssadmin(?:\.exe)?\s+delete\b
        | wmic(?:\.exe)?\s++shadowcopy\b[^;&|\r\n]*?\bdelete\b"#
    )
}

/// PowerShell with a command in base64, however short `-EncodedCommand` is
/// written and whatever switches come before it. `quote` may stand around the
/// switch, and `end` ends it.
fn encoded_command(quote: &str, end: &str) -> String {
    let switch = format!(r"[-/–—―]{quote}e(?:c|n(?:c(?:o(?:d(?:ed?\w*+)?)?)?)?)?{quote}(?={end})");
    format!(
        r#"(?:powershell|pwsh)(?:\.exe)?['"]?[\s'",@(]++
        (?:(?!{switch})[-/–—―](?:{TAKES_VALUE}\s++(?:{QUOTED}|{VALUE})|[\w:]++)[\s'",@(]++)*+
        {switch}"#
    )
}

/// A dangerous command where a command stands: at the start of a line, after
/// a separator, after `cmd /c`, or after `start` in one of those places.
pub(super) static WINDOWS: LazyLock<Regex> = LazyLock::new(|| {
    // cmd or PowerShell with its switches. A slash may also stand before the
    // command itself: `cmd /c /del x`.
    let shell = format!(
        r#"(?:\b(?:cmd|powershell|pwsh)(?:\.exe)?|%comspec%|\$env:comspec\b|\$\{{env:comspec\}})"?
        (?:
            (?:[\s'",@(]*+(?:
                -{TAKES_VALUE}\s++(?:{QUOTED}|{VALUE})
              | [/-](?!(?:{DANGEROUS}|cipher|format|sc|reg|vssadmin|wmic)(?:\.exe|\.com)?\b)[\w:]++
            ))++\s*+
          | (?:[\s'",@(]*+[/-][\w:]++)++\s++
          | \s++
        )"#
    );
    // The title of the window and the switches of `start` and Start-Process.
    let start = format!(
        r#"{START}\b(?:\s++(?:
            [-/](?:verb|wi\w*+|wo\w*+|cr\w*+|red\w*+|d)\s++(?:{QUOTED}|[^\s;&|()<>"'/-][^\s]*+)
          | [-/][\w:]++
          | "[^"\r\n]*+"
        ))*+\s++['"]?"#
    );
    let unseen = unseen();
    let command = windows_command();
    let encoded = encoded_command(r#"['"]?"#, r#"[\s'",:]"#);
    // Every `-D...` turns a protection off, except `-Debug`, `-Def...` and
    // one that is set to no.
    let defender = r#"(?:set|add)-mppreference\b[^;&|\r\n]*?\s[-–—―](?:
            exclusion\w*+
          | d(?!e[bf])\w*+(?!(?::|\s++)['"]?(?:\$false|false|0)['"]?(?=[\s;&|)]|$))
        )"#;
    let pattern = format!(
        r#"(?:
            (?:^|[;&|({{'\r\n"]|{shell})(?:\s|{unseen})*+(?:{start})?
          | (?:@|=\s*+|\b(?:do|call|else)\s++|\bif\s[^;&|\r\n]{{0,256}}?\s){start}
        )
        {WINDOWS_FOLDER}(?:
            {command}
          | (?:[a-z]:(?:[^"\r\n\\/:]*+[\\/])*+)?{encoded}
          | {defender}
        )
      | =\s*+(?:invoke-expression|iex)(?=[\s(])"#
    );
    compile(&pattern, FLAGS)
});

/// The same after a `start` in the middle of a line, where it can also be a
/// word of a sentence.
pub(super) static START_ANYWHERE: LazyLock<Regex> = LazyLock::new(|| {
    let command = windows_command();
    let encoded = encoded_command("", r#"[\s'",]"#);
    let pattern = format!(r#"\b{START}(?:\s++-f\w*+)?\s++['"]?\s*+{WINDOWS_FOLDER}(?:{command} | {encoded})"#);
    compile(&pattern, FLAGS)
});

/// Changes to Microsoft Defender: its settings, its keys in the registry, its
/// service.
pub(super) static WINDOWS_ASK: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r"\b(?:set|add)-mppreference\b
        | \breg(?:\.exe)?\s++add\b[^;&|\r\n]*windows\s*+defender
        | \b(?:set|new)-itemproperty\b[^;&|\r\n]*windows\s*+defender
        | \bmsft_mppreference\b
        | \bsc(?:\.exe)?\s++(?:stop|config|delete)\s++windefend\b
        | \b(?:stop|set|suspend)-service\b[^;&|\r\n]*\bwindefend\b
        | \bnet(?:\.exe)?\s++stop\s++windefend\b";
    compile(pattern, FLAGS)
});

/// One mark that can stand in a word without being seen in it, or that sits
/// on a letter.
pub(super) fn unseen() -> String {
    const ACCENTS: &str = "\u{300}-\u{36f}\u{1ab0}-\u{1aff}\u{1dc0}-\u{1dff}\u{20d0}-\u{20ff}\u{fe20}-\u{fe2f}";
    format!("[{INVISIBLE}{ACCENTS}]")
}
