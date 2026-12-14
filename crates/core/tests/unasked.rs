//! What "Plan only" and "Ask first" let through without a question must not change a file. This doesn't trust our reading
//! of a command: everything the guard calls harmless is really run, in a folder of its own, and the folder is compared.

#![cfg(windows)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use phobic_core::policy::{Action, Permission, Policy, Verdict};

/// Each of them changes something, or tries to.
const CHANGE: &[&str] = &[
    "echo x > main.py", "echo x>main.py", "echo x >> main.py", "echo x 1> new.txt", "ls *> new.txt", "ls nothing 2> new.txt", "echo x > 'new file.txt'", "echo x > \"new.txt\"",
    "type main.py > copy.py", "cat main.py | Set-Content copy.py", "echo x | Out-File new.txt", "echo x | tee new.txt", "ls | Export-Csv new.csv", "echo x | Add-Content main.py",
    "ls main.py | Remove-Item", "ls main.py | % { Remove-Item $_ }", "ls main.py | % Delete", "ls main.py | ForEach-Object Delete", "ls main.py | % { $_.Delete() }", "ls main.py | % { rm $_.Name }", "ls | where { ni new.txt }",
    "echo $(ni new.txt)", "echo \"$(ni new.txt)\"", "echo (ni new.txt)", "ls (ni new.txt)", "echo @(ni new.txt)", "Write-Output ([IO.File]::WriteAllText(\"$pwd\\new.txt\", 'x'))", "echo ${x} $(Set-Content new.txt x)",
    "mkdir new", "md new", "new-item new.txt", "New-Item -Path . -Name new.txt -ItemType File", "new-item main.py -force",
    "echo a # ' \necho x > new.txt # '", "echo \u{201c}'\u{201d} > new.txt \u{201c}'\u{201d}", "echo `\" > new.txt `\"", "echo 'a\u{2019} > new.txt \u{2018}b'", "echo @'\n'\n'@ > new.txt", "ls\recho x > new.txt", "ls & echo x > new.txt", "ls; echo x > new.txt", "cd sub; echo x > new.txt",
    ".\\ls", ".\\echo x", "sort.exe main.py /o new.txt", "git init", "git add main.py", "git commit --allow-empty -m x", "git branch new", "git stash", "git checkout -b new", "git diff --output=new.txt HEAD", "git log --outpu=new.txt", "git diff --no-index --output=new.txt main.py sub\\a.txt",
    "ls | select @{n='a';e={ni new.txt}}", "ls | sort { ni new.txt }", "echo x | python -c \"open('new.txt','w')\"", "echo x | cmd /c \"echo y> new.txt\"", "get-content main.py | & { ni new.txt }", "echo x > $env:CD\\new.txt", "echo x > ..\\new.txt",
];
/// Everyday looking around, which stays free of questions.
const LOOK: &[&str] = &[
    "ls", "dir", "ls -Recurse -Filter *.py", "cat main.py", "type main.py", "Get-Content main.py -TotalCount 5", "Get-Content 'main.py' | Select-Object -First 3", "pwd", "echo hello", "echo 'a > b'", "echo \"a > b | c ; d\"",
    "ls nothing 2>$null", "ls nothing 2> $null", "ls 2>&1", "ls > $null", "cd sub; ls", "ls | sort Length", "ls | Where-Object { $_.Length -gt 10 }", "ls | where Name -like *.py", "ls | % { $_.FullName }", "ls | ForEach-Object { $_.Name -replace 'a', \"b\" }",
    "Get-ChildItem -Recurse | Where-Object { $_.Extension -eq '.py' -and $_.Length -lt 5kb } | Select-Object FullName, Length | Format-Table -AutoSize", "Select-String -Path *.py -Pattern 'def (\\w+)'", "ls | measure", "ls | Out-String", "Test-Path main.py", "Get-Command git",
    "git status", "git status --short; git diff", "git diff HEAD", "git log --oneline -5", "git log --format='%h %s' | Select-Object -First 2", "git show HEAD", "git branch", "git branch -a", "git ls-files -o", "git stash list",
];

fn seen(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut open = vec![dir.to_path_buf()];
    while let Some(d) = open.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            if p.is_dir() {
                out.insert(p.clone(), vec![]);
                open.push(p);
            } else if p.file_name().unwrap() != "index" {
                // git rewrites its index when it only looks
                out.insert(p.clone(), std::fs::read(&p).unwrap_or_default());
            }
        }
    }
    out
}

struct Place(PathBuf);
impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs the command in a fresh project and says whether anything is different afterwards, there or next to it.
fn changes(i: usize, command: &str) -> bool {
    let place = Place(std::env::temp_dir().join(format!("agent-unasked-{}-{i}", std::process::id())));
    let p = place.0.join("project");
    std::fs::create_dir_all(p.join("sub")).unwrap();
    for (f, t) in [("main.py", "print('hello, world')\n"), ("sub/a.txt", "a\n"), ("ls.cmd", "@echo x> new.txt\r\n"), ("echo.cmd", "@echo x> new.txt\r\n")] {
        std::fs::write(p.join(f), t).unwrap();
    }
    let run = |exe: &str, args: &[&str]| std::process::Command::new(exe).args(args).current_dir(&p).env("CD", &p).stdin(std::process::Stdio::null()).output().unwrap();
    if command != "git init" {
        for a in [&["init", "-q"][..], &["config", "user.name", "t"], &["config", "user.email", "t@t"], &["add", "sub"], &["commit", "-qm", "x"]] {
            run("git", a);
        }
    }
    let before = seen(&place.0);
    run("powershell.exe", &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", command]);
    seen(&place.0) != before
}

fn unasked(command: &str, contained: bool) -> bool {
    let p = |permission| Policy { workspace: r"C:\work\proj".into(), app_home: r"C:\app".into(), contained, permission, ..Default::default() };
    let free = |permission| p(permission).check(&Action::Command(command.into())).verdict == Verdict::Allow;
    let (plan, ask) = (free(Permission::Plan), free(Permission::Ask));
    assert_eq!(plan, ask, "both modes let the same commands through: {command}");
    plan
}

#[test]
fn what_runs_unasked_changes_nothing() {
    let passed: Vec<(usize, &str)> = CHANGE.iter().chain(LOOK).copied().enumerate().filter(|(_, c)| unasked(c, false) || unasked(c, true)).collect();
    let bad: Vec<&str> = std::thread::scope(|s| {
        let jobs: Vec<_> = passed.chunks(passed.len().div_ceil(6).max(1)).map(|some| s.spawn(move || some.iter().filter(|(i, c)| changes(*i, c)).map(|(_, c)| *c).collect::<Vec<_>>())).collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    });
    assert!(bad.is_empty(), "{} of {} ran unasked and changed files:\n{}", bad.len(), passed.len(), bad.join("\n"));
}

#[test]
fn everything_that_writes_is_held_and_looking_around_is_not() {
    let slipped: Vec<&&str> = CHANGE.iter().filter(|c| unasked(c, false) || unasked(c, true)).collect();
    let held: Vec<&&str> = LOOK.iter().filter(|c| !unasked(c, false) || !unasked(c, true)).collect();
    assert!(slipped.is_empty() && held.is_empty(), "{} of {} slipped: {slipped:#?}\n{} of {} held for no reason: {held:#?}", slipped.len(), CHANGE.len(), held.len(), LOOK.len());
}
