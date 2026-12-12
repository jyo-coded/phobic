//! Finds the command that tells whether a project works, so the app can run it after the agent's changes instead of
//! taking the model's word for it.

use std::path::Path;

/// Commands that start a project's tests, as people write them in a request.
const RUNNERS: &[&str] = &[
    "python -m unittest", "python3 -m unittest", "python -m pytest", "python3 -m pytest", "pytest", "npm test", "npm run test", "npm t", "pnpm test", "yarn test", "bun test", "npx vitest", "npx jest", "node --test",
    "cargo test", "cargo check", "cargo build", "go test", "go vet", "go build", "dotnet test", "dotnet build", "mvn test", "gradle test", "./gradlew test", "make test", "make check", "deno test", "php vendor/bin/phpunit", "rspec",
];

/// A test command the user named in the request, e.g. "Run them with: python -m unittest -v".
pub fn named_in(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let (at, _) = RUNNERS.iter().filter_map(|r| find_word(&lower, r).map(|i| (i, r.len()))).min_by_key(|(i, len)| (*i, usize::MAX - len))?;
    if !text.is_char_boundary(at) {
        return None; // lower-casing changed the length of earlier text
    }
    let rest = &text[at..];
    // `code` ends at the closing backtick; plain text ends where the sentence goes on
    let quoted = text[..at].matches('`').count() % 2 == 1;
    let end = if quoted {
        rest.find('`').unwrap_or(rest.len())
    } else {
        let stops = ["\n", ", ", "; ", ". ", ") ", " and ", " until ", " then ", " to ", " again", " after ", " before ", " so ", " if ", " when "];
        stops.iter().filter_map(|s| rest.find(s)).min().unwrap_or(rest.len())
    };
    let cmd = rest[..end].trim().trim_end_matches(['.', ',', ';', ':', ')', '!', '?', '"', '\'']).trim();
    (!cmd.is_empty() && cmd.len() <= 160).then(|| cmd.to_string())
}

fn find_word(text: &str, word: &str) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = text[from..].find(word) {
        let at = from + i;
        let edge = |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || c == '-' || c == '_' || c == '/'));
        if edge(text[..at].chars().next_back()) && edge(text[at + word.len()..].chars().next()) {
            return Some(at);
        }
        from = at + word.len();
    }
    None
}

fn read(root: &Path, f: &str) -> String {
    std::fs::read_to_string(root.join(f)).unwrap_or_default()
}

/// The project's own test command, from the files in it.
pub fn detect(root: &Path) -> Option<String> {
    let has = |f: &str| root.join(f).exists();
    if has("package.json") {
        let v: serde_json::Value = serde_json::from_str(&read(root, "package.json")).unwrap_or_default();
        let test = v["scripts"]["test"].as_str().unwrap_or_default();
        if !test.is_empty() && !test.contains("no test specified") {
            let tool = if has("pnpm-lock.yaml") { "pnpm" } else if has("yarn.lock") { "yarn" } else if has("bun.lockb") || has("bun.lock") { "bun run" } else { "npm" };
            return Some(format!("{tool} test"));
        }
    }
    if has("Cargo.toml") {
        return Some("cargo test".into());
    }
    if has("go.mod") {
        return Some("go test ./...".into());
    }
    let names = |dir: &Path| -> Vec<String> { std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect()).unwrap_or_default() };
    let top = names(root);
    if top.iter().any(|n| n.ends_with(".sln") || n.ends_with(".slnx") || n.ends_with(".csproj")) {
        return Some(if top.iter().any(|n| n.to_lowercase().contains("test")) { "dotnet test" } else { "dotnet build" }.into());
    }
    if has("pom.xml") {
        return Some("mvn -q test".into());
    }
    if has("gradlew.bat") || has("gradlew") {
        return Some(if cfg!(windows) { ".\\gradlew.bat test" } else { "./gradlew test" }.into());
    }
    // Python: pytest when the project uses it, otherwise the standard library's runner
    let is_test = |n: &String| n.ends_with(".py") && (n.starts_with("test_") || n.ends_with("_test.py"));
    let folder = ["tests", "test"].into_iter().find(|d| names(&root.join(d)).iter().any(is_test));
    if top.iter().any(is_test) || folder.is_some() {
        let python = if cfg!(windows) { "python" } else { "python3" };
        let mut sample: String = top.iter().filter(|n| is_test(n)).take(5).map(|n| read(root, n)).collect();
        if let Some(d) = folder {
            sample.extend(names(&root.join(d)).iter().filter(|n| is_test(n)).take(5).map(|n| read(root, &format!("{d}/{n}"))));
        }
        let pytest = has("pytest.ini") || has("conftest.py") || read(root, "pyproject.toml").contains("[tool.pytest") || sample.contains("import pytest") || !sample.contains("unittest");
        return Some(match (pytest, folder) {
            (true, _) => format!("{python} -m pytest -q"),
            (false, Some(d)) if !top.iter().any(is_test) => format!("{python} -m unittest discover -s {d}"),
            (false, _) => format!("{python} -m unittest"),
        });
    }
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Passed,
    Failed,
    /// It says nothing about the code: the tool is missing, or there are no tests
    Unclear,
}

pub fn judge(code: Option<i32>, output: &str) -> Verdict {
    let o = output.to_lowercase();
    let missing = ["no module named pytest", "is not recognized as", "command not found", "no tests ran", "no test files", "missing script: \"test\"", "no tests found", "collected 0 items"].iter().any(|s| o.contains(s));
    match code {
        Some(0) if !o.contains("collected 0 items") => Verdict::Passed,
        _ if missing => Verdict::Unclear,
        Some(_) => Verdict::Failed,
        None => Verdict::Unclear, // stopped by the time limit
    }
}

/// Files whose changes can't break anything a test would notice.
pub fn worth_checking(path: &str) -> bool {
    let p = path.to_lowercase();
    ![".md", ".txt", ".rst", ".png", ".jpg", ".svg", ".ico", ".gitignore", "license"].iter().any(|e| p.ends_with(e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_named_in_a_request() {
        for (text, want) in [
            ("The tests fail. Run them with: python -m unittest -v", Some("python -m unittest -v")),
            ("make sure all tests pass (python -m unittest).", Some("python -m unittest")),
            ("Run `npm test -- --watch=false` and fix it", Some("npm test -- --watch=false")),
            ("Use cargo test and then commit", Some("cargo test")),
            ("run pytest -q tests/test_a.py until it passes", Some("pytest -q tests/test_a.py")),
            ("Why is my-pytest-plugin slow?", None),
            ("Write a poem", None),
        ] {
            assert_eq!(named_in(text).as_deref(), want, "{text}");
        }
    }

    #[test]
    fn detects_the_test_command() {
        let dir = std::env::temp_dir().join(format!("agent-checks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("tests")).unwrap();
        assert_eq!(detect(&dir), None);
        std::fs::write(dir.join("tests/test_a.py"), "import unittest").unwrap();
        assert!(detect(&dir).unwrap().ends_with("-m unittest discover -s tests"));
        std::fs::write(dir.join("tests/test_b.py"), "def test_x(): pass\nimport pytest").unwrap();
        assert!(detect(&dir).unwrap().ends_with("-m pytest -q"));
        std::fs::write(dir.join("package.json"), r#"{"scripts":{"test":"echo \"Error: no test specified\" && exit 1"}}"#).unwrap();
        assert!(detect(&dir).unwrap().contains("pytest"));
        std::fs::write(dir.join("package.json"), r#"{"scripts":{"test":"vitest run"}}"#).unwrap();
        assert_eq!(detect(&dir).unwrap(), "npm test");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn verdicts() {
        assert_eq!(judge(Some(0), "OK"), Verdict::Passed);
        assert_eq!(judge(Some(1), "FAILED (failures=1)"), Verdict::Failed);
        assert_eq!(judge(Some(1), "No module named pytest"), Verdict::Unclear);
        assert_eq!(judge(None, "..."), Verdict::Unclear);
    }
}
