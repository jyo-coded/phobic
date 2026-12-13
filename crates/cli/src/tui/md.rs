//! Markdown as it is written: each finished line of the model becomes lines of the terminal, and nothing that was printed
//! ever has to change. Tables are the exception: they are held back until their last row is known.

use super::style::{width_of, Line, Style};
use super::themes::Look;

#[derive(Default)]
pub struct Markdown {
    /// Inside a code block: its language
    code: Option<String>,
    /// Inside a comment or a text of several lines in that code
    open: Option<&'static str>,
    table: Vec<Vec<String>>,
    blank: bool,
}

impl Markdown {
    /// One finished line of the source.
    pub fn line(&mut self, src: &str, width: usize, look: &Look) -> Vec<Line> {
        let (trim, mut out) = (src.trim_start(), vec![]);
        if let Some(lang) = &self.code {
            if trim.starts_with("```") {
                (self.code, self.open) = (None, None);
                return vec![];
            }
            let lang = lang.clone();
            return code(src, &lang, &mut self.open, look).wrap(width.saturating_sub(2), 2).into_iter().map(|l| Line::of("  ", Style::default()).join(l)).collect();
        }
        if trim.starts_with('|') && trim.trim_end().ends_with('|') && trim.len() > 2 {
            self.table.push(trim.trim().trim_matches('|').split('|').map(|c| c.trim().to_string()).collect());
            return vec![];
        }
        out.extend(self.finish(width, look));
        if trim.starts_with("```") {
            let lang = trim.trim_matches('`').trim().split_whitespace().next().unwrap_or_default().to_lowercase();
            if !lang.is_empty() {
                out.push(Line::of(format!("  {lang}"), look.dim().italic()));
            }
            (self.code, self.blank) = (Some(lang), false);
            return out;
        }
        if trim.is_empty() {
            if !std::mem::replace(&mut self.blank, true) {
                out.push(Line::new());
            }
            return out;
        }
        self.blank = false;
        let indent = src.len() - trim.len();
        let level = trim.chars().take_while(|c| *c == '#').count();
        if (1..=6).contains(&level) && trim[level..].starts_with(' ') {
            let head = inline(trim[level..].trim(), look.s(look.accent).bold(), look);
            out.extend(Line::of("#".repeat(level) + " ", look.dim()).join(head).wrap(width, level + 1));
        } else if trim.len() >= 3 && trim.chars().all(|c| matches!(c, '-' | '*' | '_' | ' ')) && trim.chars().filter(|c| *c != ' ').count() >= 3 {
            out.push(Line::of("─".repeat(width.min(48)), look.s(look.line)));
        } else if let Some(rest) = trim.strip_prefix('>') {
            for l in inline(rest.trim(), look.quiet().italic(), look).wrap(width.saturating_sub(2), 0) {
                out.push(Line::of("▏ ", look.s(look.accent)).join(l));
            }
        } else if let Some((mark, rest)) = bullet(trim) {
            let (rest, mark) = match rest.strip_prefix("[ ] ").map(|r| (r, "○")).or_else(|| rest.strip_prefix("[x] ").or(rest.strip_prefix("[X] ")).map(|r| (r, "✓"))) {
                Some((r, m)) => (r, m.to_string()),
                None => (rest, mark),
            };
            let pad = indent.min(12);
            let hang = pad + width_of(&mark) + 1;
            out.extend(Line::of(" ".repeat(pad), Style::default()).add(format!("{mark} "), look.s(look.accent)).join(inline(rest, look.text(), look)).wrap(width, hang));
        } else {
            out.extend(Line::of(" ".repeat(indent.min(12)), Style::default()).join(inline(trim, look.text(), look)).wrap(width, 0));
        }
        out
    }

    /// The line that is still being written, as far as it is known.
    pub fn partial(&self, src: &str, width: usize, look: &Look) -> Vec<Line> {
        let trim = src.trim_start();
        // a fence or a table row means nothing yet
        if trim.is_empty() || trim.starts_with("``") || (self.code.is_none() && trim.starts_with('|')) {
            return vec![];
        }
        let mut copy = Markdown { code: self.code.clone(), open: self.open, table: vec![], blank: false };
        copy.line(src, width, look)
    }

    /// Nothing more comes: what was held back.
    pub fn finish(&mut self, width: usize, look: &Look) -> Vec<Line> {
        let rows = std::mem::take(&mut self.table);
        let Some(cols) = rows.iter().map(Vec::len).max() else { return vec![] };
        let divider = |r: &Vec<String>| !r.is_empty() && r.iter().all(|c| !c.is_empty() && c.chars().all(|c| matches!(c, '-' | ':' | ' ')));
        let headed = rows.get(1).is_some_and(divider);
        let rows: Vec<Vec<Line>> = rows
            .iter()
            .filter(|r| !divider(r))
            .enumerate()
            .map(|(i, r)| (0..cols).map(|c| inline(r.get(c).map(String::as_str).unwrap_or_default(), if i == 0 && headed { look.strong() } else { look.text() }, look)).collect())
            .collect();
        // every column gets what it needs; if that is too much, the widest give way
        let mut need: Vec<usize> = (0..cols).map(|c| rows.iter().map(|r| r[c].width()).max().unwrap_or(0).max(1)).collect();
        let room = width.saturating_sub(3 * cols + 1).max(cols * 3);
        while need.iter().sum::<usize>() > room {
            let i = (0..cols).max_by_key(|i| need[*i]).unwrap();
            need[i] -= 1;
        }
        let edge = look.s(look.line);
        let rule = |l: &str, m: &str, r: &str| Line::of(format!("{l}{}{r}", need.iter().map(|w| "─".repeat(w + 2)).collect::<Vec<_>>().join(m)), edge);
        let mut out = vec![rule("┌", "┬", "┐")];
        for (i, r) in rows.iter().enumerate() {
            let cells: Vec<Vec<Line>> = r.iter().zip(&need).map(|(c, w)| wrap_cell(c, *w)).collect();
            for k in 0..cells.iter().map(Vec::len).max().unwrap_or(1) {
                let mut l = Line::of("│", edge);
                for (c, w) in cells.iter().zip(&need) {
                    l = l.add(" ", Style::default()).join(c.get(k).cloned().unwrap_or_default().fill(*w, Style::default())).add(" │", edge);
                }
                out.push(l);
            }
            if i == 0 && headed && rows.len() > 1 {
                out.push(rule("├", "┼", "┤"));
            }
        }
        out.push(rule("└", "┴", "┘"));
        out
    }
}

/// A cell may be narrower than `wrap` allows, so long words are broken here.
fn wrap_cell(l: &Line, w: usize) -> Vec<Line> {
    if w >= 4 { l.wrap(w, 0) } else { vec![l.clone().cut(w)] }
}

/// "- ", "* ", "+ ", "12. "
fn bullet(t: &str) -> Option<(String, &str)> {
    if let Some(r) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).or_else(|| t.strip_prefix("+ ")) {
        return Some(("•".into(), r.trim_start()));
    }
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    let rest = t.get(digits..)?.strip_prefix(". ").or_else(|| t.get(digits..)?.strip_prefix(") "))?;
    (1..=3).contains(&digits).then(|| (format!("{}.", &t[..digits]), rest.trim_start()))
}

/// Bold, italic, struck through, code and links inside a line.
pub fn inline(text: &str, base: Style, look: &Look) -> Line {
    let (mut line, mut rest, mut before) = (Line::new(), text, ' ');
    let mut plain = String::new();
    while let Some(c) = rest.chars().next() {
        let marks = [("**", base.bold()), ("__", base.bold()), ("~~", base.strike()), ("*", base.italic()), ("_", base.italic())];
        let mut took = None;
        if c == '`' {
            let n = rest.chars().take_while(|c| *c == '`').count();
            if let Some(end) = rest[n..].find(&"`".repeat(n)) {
                took = Some((n + end + n, Line::of(rest[n..n + end].trim(), look.s(look.code[1]))));
            }
        } else if c == '[' {
            if let Some((name, after)) = rest[1..].split_once("](") {
                if let Some((url, _)) = after.split_once(')').filter(|_| !name.contains('[')) {
                    let mut l = inline(name, base.underline(), look);
                    if url != name {
                        l.push(format!(" ({url})"), look.dim());
                    }
                    took = Some((1 + name.len() + 2 + url.len() + 1, l));
                }
            }
        } else if c == '\\' && rest[1..].starts_with(|c: char| c.is_ascii_punctuation()) {
            plain.push_str(&rest[1..2]);
            rest = &rest[2..];
            continue;
        } else {
            for (m, style) in marks {
                // snake_case and 2 * 3 are not emphasis
                let opens = rest.starts_with(m) && rest[m.len()..].starts_with(|c: char| !c.is_whitespace() && c != m.chars().next().unwrap()) && (!m.starts_with('_') || !before.is_alphanumeric());
                if !opens {
                    continue;
                }
                let body = &rest[m.len()..];
                let close = body.match_indices(m).map(|(i, _)| i).find(|i| *i > 0 && !body[..*i].ends_with(char::is_whitespace) && (!m.starts_with('_') || !body[i + m.len()..].starts_with(char::is_alphanumeric)) && !(m.len() == 1 && body[i + 1..].starts_with(m)));
                if let Some(end) = close {
                    took = Some((m.len() * 2 + end, inline(&body[..end], style, look)));
                    break;
                }
            }
        }
        match took {
            Some((n, l)) => {
                line.push(std::mem::take(&mut plain), base);
                line = line.join(l);
                before = ' ';
                rest = &rest[n..];
            }
            None => {
                plain.push(c);
                before = c;
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    line.push(plain, base);
    line
}

const WORDS: &str = " abstract and any as assert async await begin break case catch class const constexpr continue crate def default defer del delete do done elif else end enum esac except export extends extern false False fi final finally fn for foreach from func function global go if impl implements import in include interface internal is lambda let local loop match mod module move mut namespace new nil None nonlocal not null nullptr of operator or override package pass private protected pub public raise readonly ref return select self sizeof static struct super switch template then this throw throws trait true True try type typedef typeof union unsafe until use using var virtual void volatile when where while with yield ";

/// A line of code in colour. Good enough for most languages, and it never holds up the text.
pub fn code(src: &str, lang: &str, open: &mut Option<&'static str>, look: &Look) -> Line {
    let [kw, text, num, call, kind, com] = look.code.map(|c| look.s(c));
    let hash = matches!(lang, "python" | "py" | "bash" | "sh" | "shell" | "zsh" | "ruby" | "rb" | "yaml" | "yml" | "toml" | "powershell" | "ps1" | "dockerfile" | "makefile" | "perl" | "r" | "ini" | "conf" | "");
    let dash = matches!(lang, "sql" | "lua" | "haskell" | "hs");
    let slash = !hash && !dash && !matches!(lang, "html" | "xml" | "json" | "css" | "diff" | "text" | "txt" | "md" | "markdown") || lang == "jsonc";
    let mut l = Line::new();
    if lang == "diff" {
        let s = match src.chars().next() { Some('+') => look.s(look.ok), Some('-') => look.s(look.bad), Some('@') => com, _ => look.text() };
        return Line::of(src, s);
    }
    if matches!(lang, "text" | "txt" | "md" | "markdown" | "console" | "output") {
        return Line::of(src, look.text());
    }
    let mut rest = src;
    if let Some(end) = *open {
        let style = if end == "*/" || end == "-->" { com } else { text };
        match rest.find(end) {
            Some(i) => {
                l.push(&rest[..i + end.len()], style);
                (rest, *open) = (&rest[i + end.len()..], None);
            }
            None => return Line::of(src, style),
        }
    }
    while let Some(c) = rest.chars().next() {
        let starts = |m: &str| rest.starts_with(m);
        if (hash && c == '#') || (slash && starts("//")) || (dash && starts("--")) {
            l.push(rest, com);
            break;
        }
        let block = if !hash && starts("/*") { Some(("*/", com)) } else if starts("<!--") { Some(("-->", com)) } else if starts("\"\"\"") { Some(("\"\"\"", text)) } else if starts("'''") { Some(("'''", text)) } else { None };
        if let Some((end, style)) = block {
            let skip = if end == "-->" { 4 } else { end.len() };
            match rest[skip..].find(end) {
                Some(i) => {
                    let n = skip + i + end.len();
                    l.push(&rest[..n], style);
                    rest = &rest[n..];
                    continue;
                }
                None => {
                    l.push(rest, style);
                    *open = Some(end);
                    break;
                }
            }
        }
        let n;
        let style;
        if matches!(c, '"' | '\'' | '`') {
            // a lifetime in Rust is no text
            let life = c == '\'' && matches!(lang, "rust" | "rs") && !rest[1..].chars().nth(1).is_some_and(|x| x == '\'') && !rest[1..].starts_with('\\');
            let (mut end, mut skip) = (None, false);
            for (i, x) in rest.char_indices().skip(1) {
                if skip {
                    skip = false;
                } else if x == '\\' {
                    skip = true;
                } else if x == c {
                    end = Some(i + 1);
                    break;
                }
            }
            n = if life { 1 } else { end.unwrap_or(rest.len()) };
            style = if life { kind } else { text };
        } else if c.is_ascii_digit() {
            n = rest.find(|x: char| !(x.is_ascii_alphanumeric() || x == '.' || x == '_')).unwrap_or(rest.len());
            style = num;
        } else if c.is_alphabetic() || c == '_' || c == '@' {
            n = rest[c.len_utf8()..].find(|x: char| !(x.is_alphanumeric() || x == '_')).map(|i| i + c.len_utf8()).unwrap_or(rest.len());
            let word = &rest[..n];
            style = if WORDS.contains(&format!(" {word} ")) || (lang == "sql" && WORDS.contains(&format!(" {} ", word.to_lowercase()))) {
                kw
            } else if c == '@' {
                com
            } else if rest[n..].starts_with('(') || rest[n..].starts_with('!') && matches!(lang, "rust" | "rs") {
                call
            } else if c.is_uppercase() {
                kind
            } else {
                look.text()
            };
        } else {
            n = c.len_utf8();
            style = look.quiet();
        }
        l.push(&rest[..n], style);
        rest = &rest[n..];
    }
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(src: &str, width: usize) -> Vec<String> {
        let (look, mut m) = (Look::terminal(false), Markdown::default());
        let mut out: Vec<Line> = src.lines().flat_map(|l| m.line(l, width, &look)).collect();
        out.extend(m.finish(width, &look));
        out.iter().map(Line::text).collect()
    }

    #[test]
    fn marks_go_and_text_stays() {
        assert_eq!(show("a **bold** and `x*y*z` and snake_case_name and 2 * 3 * 4", 80), ["a bold and x*y*z and snake_case_name and 2 * 3 * 4"]);
        assert_eq!(show("**unfinished and *half", 80), ["**unfinished and *half"]);
        assert_eq!(show("[docs](https://a.example)", 80), ["docs (https://a.example)"]);
        assert_eq!(show("- one\n  - two\n1. three\n- [x] done", 80), ["• one", "  • two", "1. three", "✓ done"]);
        assert_eq!(show("äö **ü** 漢字 *é*", 80), ["äö ü 漢字 é"]);
    }

    #[test]
    fn code_is_kept_exactly() {
        assert_eq!(show("```python\ndef f(x):\n    return '#' # c\n```\nafter", 80), ["  python", "  def f(x):", "      return '#' # c", "after"]);
        let (look, mut open) = (Look::terminal(false), None);
        for (src, lang) in [("let x: &'a str = \"q\\\"\"; // c", "rust"), ("/* a", "c"), ("b */ int x;", "c"), ("x = \"\"\"é", "py"), ("end\"\"\" + 1", "py"), ("'unclosed", "js"), ("", "js")] {
            assert_eq!(code(src, lang, &mut open, &look).text(), src);
        }
        assert!(open.is_none());
    }

    #[test]
    fn tables_fit_the_window() {
        let t = "| Name | What it does |\n|---|---|\n| a | a longer explanation of things |\n| b | short |\n";
        for w in [80, 30, 18] {
            let l = show(t, w);
            assert!(l.iter().all(|x| width_of(x) <= w.max(14) && width_of(x) == width_of(&l[0])), "{w}: {l:#?}");
        }
        assert_eq!(show("| just | this |", 40).len(), 3);
    }
}
