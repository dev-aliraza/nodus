//! Markdown as the app reads it in plain text: `stripMarkdown` (CARD-027),
//! which card previews and doc cards (DOC-011, DOC-012) share.

use crate::js;

fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// CARD-027: `stripMarkdown`, as its four regular expressions run in V8.
pub fn strip_markdown(text: &str) -> String {
    // /```[\s\S]*?```/g → ' '
    let mut s = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("```") {
        let after = &rest[open + 3..];
        let Some(close) = after.find("```") else {
            break;
        };
        s.push_str(&rest[..open]);
        s.push(' ');
        rest = &after[close + 3..];
    }
    s.push_str(rest);

    // /\[([^\]]+)\]\([^)]*\)/g → '$1'
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '['
            && let Some(close) = chars[i + 1..].iter().position(|&c| c == ']').map(|p| p + i + 1)
            && close > i + 1
            && chars.get(close + 1) == Some(&'(')
            && let Some(end) = chars[close + 2..].iter().position(|&c| c == ')').map(|p| p + close + 2)
        {
            out.extend(&chars[i + 1..close]);
            i = end + 1;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }

    // /(\*\*|__|`)/g → ''
    let chars: Vec<char> = out.chars().collect();
    let mut s = String::with_capacity(out.len());
    let mut i = 0;
    while i < chars.len() {
        let pair = (chars[i], chars.get(i + 1).copied());
        if matches!(pair, ('*', Some('*')) | ('_', Some('_'))) {
            i += 2;
        } else if chars[i] == '`' {
            i += 1;
        } else {
            s.push(chars[i]);
            i += 1;
        }
    }

    // /^\s{0,3}(#{1,6}|>)\s+/gm → ''
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        let at_line_start = i == 0 || is_line_terminator(chars[i - 1]);
        if at_line_start && let Some(end) = heading_marker(&chars, i) {
            i = end;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

/// The end of `\s{0,3}(#{1,6}|>)\s+` matched at `at`, backtracking as a
/// regular expression does.
fn heading_marker(chars: &[char], at: usize) -> Option<usize> {
    let lead_max = chars[at..].iter().take(3).take_while(|&&c| js::is_space(c)).count();
    for lead in (0..=lead_max).rev() {
        let q = at + lead;
        let markers: Vec<usize> = match chars.get(q) {
            Some('>') => vec![q + 1],
            Some('#') => {
                let hashes = chars[q..].iter().take(6).take_while(|&&c| c == '#').count();
                (1..=hashes).rev().map(|h| q + h).collect()
            }
            _ => vec![],
        };
        for m in markers {
            let ws = chars[m..].iter().take_while(|&&c| js::is_space(c)).count();
            if ws > 0 {
                return Some(m + ws);
            }
        }
    }
    None
}
