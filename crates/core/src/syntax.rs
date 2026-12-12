//! Checks the syntax of a file the moment the agent writes it.
//!
//! Small models drop a bracket or a closing quote now and then, and then "finish" without noticing. Telling them
//! straight away, with the line, costs nothing and saves several rounds. A file that already had errors is not
//! reported again, so unusual code never blocks the agent.

use std::path::Path;

use tree_sitter::{Language, Node, Parser};

#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub line: usize,
    pub message: String,
}

fn language(path: &Path) -> Option<Language> {
    Some(match path.extension()?.to_str()?.to_lowercase().as_str() {
        "py" | "pyw" | "pyi" => tree_sitter_python::LANGUAGE.into(),
        "js" | "mjs" | "cjs" | "jsx" => tree_sitter_javascript::LANGUAGE.into(),
        "ts" | "mts" | "cts" => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        "tsx" => tree_sitter_typescript::LANGUAGE_TSX.into(),
        "rs" => tree_sitter_rust::LANGUAGE.into(),
        "go" => tree_sitter_go::LANGUAGE.into(),
        "java" => tree_sitter_java::LANGUAGE.into(),
        "cs" => tree_sitter_c_sharp::LANGUAGE.into(),
        "php" => tree_sitter_php::LANGUAGE_PHP.into(),
        _ => return None,
    })
}

/// JSON files that may contain comments.
fn relaxed_json(path: &Path) -> bool {
    let p = path.to_string_lossy().replace('\\', "/").to_lowercase();
    let name = p.rsplit('/').next().unwrap_or_default();
    name.starts_with("tsconfig") || name.starts_with("jsconfig") || name.contains("eslintrc") || p.contains("/.vscode/") || name.ends_with("devcontainer.json")
}

fn first_error<'a>(node: Node<'a>) -> Option<Node<'a>> {
    if !node.has_error() && !node.is_missing() {
        return None;
    }
    if node.is_missing() {
        return Some(node);
    }
    let mut cursor = node.walk();
    let inner = node.children(&mut cursor).find_map(first_error);
    inner.or_else(|| node.is_error().then_some(node))
}

fn problem(path: &Path, text: &str) -> Option<Problem> {
    if text.len() > 400_000 {
        return None;
    }
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
        if relaxed_json(path) || text.trim().is_empty() {
            return None;
        }
        return serde_json::from_str::<serde::de::IgnoredAny>(text).err().map(|e| Problem { line: e.line(), message: e.to_string() });
    }
    let mut parser = Parser::new();
    parser.set_language(&language(path)?).ok()?;
    let tree = parser.parse(text, None)?;
    let bad = first_error(tree.root_node())?;
    let row = bad.start_position().row;
    let line = text.lines().nth(row).unwrap_or_default().trim();
    let shown: String = line.chars().take(120).collect();
    let mut message = if bad.is_missing() { format!("`{}` is missing near `{shown}`", bad.kind()) } else { format!("this can't be parsed: `{shown}`") };
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("py")) {
        for q in ["\"\"\"", "'''"] {
            if text.matches(q).count() % 2 == 1 {
                let at = text.lines().position(|l| l.matches(q).count() % 2 == 1).unwrap_or(row);
                return Some(Problem { line: at + 1, message: format!("a text that starts with {q} is never closed with {q}: `{}`", text.lines().nth(at).unwrap_or_default().trim().chars().take(120).collect::<String>()) });
            }
        }
    }
    if let Some((open, close)) = [('(', ')'), ('[', ']'), ('{', '}')].into_iter().find(|(o, c)| text.matches(*o).count() != text.matches(*c).count()) {
        message.push_str(&format!(" (the file has {} `{open}` but {} `{close}`)", text.matches(open).count(), text.matches(close).count()));
    }
    Some(Problem { line: row + 1, message })
}

/// A syntax error this change introduced, if any.
pub fn check(path: &Path, before: Option<&str>, after: &str) -> Option<Problem> {
    let p = problem(path, after)?;
    match before {
        Some(b) if problem(path, b).is_some() => None,
        _ => Some(p),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bad(name: &str, text: &str) -> Option<Problem> {
        check(Path::new(name), None, text)
    }

    #[test]
    fn finds_the_mistakes_small_models_make() {
        // the exact mistake seen in testing: a docstring closed with one quote
        let p = bad("a.py", "\"\"\"Small text statistics helpers.\"\n\ndef word_count(text):\n    return len(text.split())\n").unwrap();
        assert!(p.line == 1 && p.message.contains("never closed"), "{p:?}");
        let p = bad("a.py", "def f(x):\n    return (x + 1\n\ndef g():\n    pass\n").unwrap();
        assert!(p.message.contains("1 `(`") || p.message.contains("`(`"), "{p:?}");
        assert!(bad("a.js", "function f() { return 1;\n").is_some());
        assert!(bad("a.tsx", "const a = <div>{x}</div>;\nexport default a;\n").is_none());
        assert!(bad("a.ts", "const a: number = ;\n").is_some());
        assert!(bad("a.rs", "fn main() { println!(\"hi\") }\n").is_none());
        assert!(bad("a.rs", "fn main() { let x = ; }\n").is_some());
        assert_eq!(bad("a.json", "{\"a\": 1,}").unwrap().line, 1);
        assert!(bad("tsconfig.json", "{ // a comment\n}").is_none());
    }

    #[test]
    fn valid_or_unknown_files_pass() {
        for (n, t) in [("a.py", "async def f(*, a: int = 1) -> None:\n    match a:\n        case 1: ...\n"), ("a.go", "package main\n\nfunc main() {}\n"), ("a.java", "class A { void f() { int x = 1; } }"), ("a.cs", "var x = 1; Console.WriteLine($\"{x}\");"), ("a.php", "<?php echo 'x';"), ("a.txt", "((("), ("Makefile", "all:\n"), ("e.json", "")] {
            assert_eq!(bad(n, t), None, "{n}");
        }
    }

    #[test]
    fn errors_that_were_there_before_are_not_reported() {
        assert!(check(Path::new("a.py"), Some("def f(:\n"), "def f(:\n    pass\n").is_none());
    }
}
