use std::path::Path;
use std::process::Command;

use crate::util::{Result, available, say};

#[derive(Debug, PartialEq, Eq)]
pub struct Slow {
    pub repeat: u32,
}

pub fn parse(args: &[String]) -> Result<Option<Slow>> {
    let mut slow = false;
    let mut repeat = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--slow" => slow = true,
            "--repeat" => {
                let count = args
                    .next()
                    .and_then(|count| count.parse().ok())
                    .filter(|&count| count > 0)
                    .ok_or("--repeat takes how many times to run the changed tests (1 or more).")?;
                repeat = Some(count);
            }
            other => return Err(format!("check-fast does not take `{other}`.")),
        }
    }
    match (slow, repeat) {
        (true, repeat) => Ok(Some(Slow {
            repeat: repeat.unwrap_or(10),
        })),
        (false, None) => Ok(None),
        (false, Some(_)) => Err("--repeat goes with --slow.".to_string()),
    }
}

const CORES: &str = "2";

const JITTER: &str = "20";

pub fn command(program: &Path, args: &[String]) -> Command {
    let mut command = match held() {
        Some(prefix) => {
            let mut command = Command::new(prefix[0]);
            command.args(&prefix[1..]).arg(program);
            command
        }
        None => Command::new(program),
    };
    command
        .args(args)
        .env("KCHESS_CORES", CORES)
        .env("TOKIO_WORKER_THREADS", CORES)
        .env("KCHESS_TEST_JITTER", JITTER);
    command
}

fn held() -> Option<&'static [&'static str]> {
    if cfg!(target_os = "macos") {
        Some(&["taskpolicy", "-c", "utility"])
    } else if cfg!(target_os = "linux") && available("taskset", &["--version"]) {
        Some(&["taskset", "-c", "0,1"])
    } else {
        None
    }
}

pub fn announce(slow: &Slow) {
    let how = match held() {
        Some(prefix) => format!("under `{}`", prefix.join(" ")),
        None => "with nothing to hold them to fewer cores here".to_string(),
    };
    say(&format!(
        "Slow run: tests {how}, KCHESS_CORES={CORES}, TOKIO_WORKER_THREADS={CORES}, \
         KCHESS_TEST_JITTER={JITTER}, the \
         changed tests {} times.",
        slow.repeat
    ));
}

pub fn repeat_commands(
    packages: &[String],
    tests: &[String],
    repeat: u32,
    nextest: bool,
) -> Vec<Vec<String>> {
    let mut commands = Vec::new();
    let others: Vec<&String> = packages
        .iter()
        .filter(|package| *package != crate::members::APP)
        .collect();
    let app = packages.is_empty()
        || packages
            .iter()
            .any(|package| package == crate::members::APP);
    let names = |command: &mut Vec<String>| command.extend(tests.iter().cloned());
    if packages.is_empty() || !others.is_empty() {
        let mut command: Vec<String> = vec!["nextest".into(), "run".into(), "--locked".into()];
        if nextest {
            command.extend([
                "--no-tests=pass".into(),
                "--stress-count".into(),
                repeat.to_string(),
            ]);
        } else {
            command[0] = "test".into();
            command.remove(1);
        }
        if packages.is_empty() {
            command.extend(["--workspace", "--exclude", crate::members::APP].map(String::from));
        }
        for package in &others {
            command.extend(["-p".to_string(), (*package).clone()]);
        }
        if nextest {
            command.extend(["-E".to_string(), filter(tests)]);
            commands.push(command);
        } else {
            command.push("--".into());
            names(&mut command);
            commands.extend((0..repeat).map(|_| command.clone()));
        }
    }
    if app {
        let mut command: Vec<String> = ["test", "--locked", "-p", crate::members::APP, "--"]
            .map(String::from)
            .to_vec();
        names(&mut command);
        commands.extend((0..repeat).map(|_| command.clone()));
    }
    commands
}

fn filter(tests: &[String]) -> String {
    format!("test(/(^|::)({})$/)", tests.join("|"))
}

pub fn changed_tests(repo: &Path, base: &str) -> Result<Vec<String>> {
    let git = |args: &[&str]| crate::util::git(repo, args, &[0]);
    let diff = git(&[
        "diff",
        "-U0",
        "--no-color",
        "--no-ext-diff",
        base,
        "--",
        "*.rs",
    ])?;
    let mut tests = Vec::new();
    for (file, lines) in changed_lines(&diff) {
        if let Ok(source) = std::fs::read_to_string(repo.join(&file)) {
            tests.extend(tests_at(&source, Some(&lines)));
        }
    }
    for file in git(&["ls-files", "--others", "--exclude-standard", "--", "*.rs"])?.lines() {
        if let Ok(source) = std::fs::read_to_string(repo.join(file)) {
            tests.extend(tests_at(&source, None));
        }
    }
    tests.sort();
    tests.dedup();
    Ok(tests)
}

fn changed_lines(diff: &str) -> Vec<(String, Vec<usize>)> {
    let mut files: Vec<(String, Vec<usize>)> = Vec::new();
    let mut deleted = false;
    for line in diff.lines() {
        if let Some(file) = line.strip_prefix("+++ b/") {
            files.push((file.to_string(), Vec::new()));
            deleted = false;
        } else if line == "+++ /dev/null" {
            deleted = true;
        } else if let Some(hunk) = line.strip_prefix("@@ ")
            && !deleted
            && let Some(lines) = files.last_mut().map(|(_, lines)| lines)
            && let Some(new) = hunk.split(' ').nth(1).and_then(|new| new.strip_prefix('+'))
        {
            let mut parts = new.split(',');
            let start: usize = parts.next().and_then(|n| n.parse().ok()).unwrap_or(1);
            let count: usize = parts.next().and_then(|n| n.parse().ok()).unwrap_or(1);
            lines.extend(start.max(1)..start.max(1) + count.max(1));
        }
    }
    files
}

fn tests_at(source: &str, lines: Option<&[usize]>) -> Vec<String> {
    let text: Vec<&str> = source.lines().collect();
    let mut tests = Vec::new();
    let mut add = |index: usize| {
        if let Some(name) = test_named_at(&text, index)
            && !tests.contains(&name)
        {
            tests.push(name);
        }
    };
    match lines {
        Some(lines) => {
            for &line in lines {
                let index = line.saturating_sub(1).min(text.len().saturating_sub(1));
                if let Some(index) =
                    fn_below_preamble(&text, index).or_else(|| fn_at_or_above(&text, index))
                {
                    add(index);
                }
            }
        }
        None => (0..text.len()).for_each(add),
    }
    tests
}

fn fn_below_preamble(text: &[&str], index: usize) -> Option<usize> {
    (index..text.len())
        .take_while(|&index| fn_name(text[index]).is_some() || preamble(text[index]))
        .find(|&index| fn_name(text[index]).is_some())
}

fn fn_at_or_above(text: &[&str], index: usize) -> Option<usize> {
    (0..=index)
        .rev()
        .find(|&index| fn_name(text.get(index).copied().unwrap_or("")).is_some())
}

fn preamble(line: &str) -> bool {
    let line = line.trim();
    line.starts_with("#[")
        || line.starts_with("//")
        || line.ends_with(")]")
        || line.ends_with(',')
        || line.ends_with('(')
}

fn test_named_at(text: &[&str], index: usize) -> Option<String> {
    let name = fn_name(text[index])?;
    let attributes = text[..index]
        .iter()
        .rev()
        .map(|line| line.trim())
        .take_while(|line| preamble(line));
    attributes
        .into_iter()
        .any(|line| {
            line.starts_with("#[")
                && line
                    .trim_start_matches("#[")
                    .split(['(', ']'])
                    .next()
                    .is_some_and(|path| path == "test" || path.ends_with("::test"))
        })
        .then_some(name)
}

fn fn_name(line: &str) -> Option<String> {
    let mut rest = line.trim_start();
    if let Some(visible) = rest.strip_prefix("pub") {
        rest = match visible.strip_prefix('(') {
            Some(scope) => scope.split_once(')')?.1,
            None => visible,
        }
        .trim_start();
    }
    for qualifier in ["const ", "async ", "unsafe "] {
        rest = rest.strip_prefix(qualifier).unwrap_or(rest);
    }
    let name: String = rest
        .strip_prefix("fn ")?
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repeat_count_without_slow_is_refused_whatever_the_count() {
        let parsed =
            |args: &[&str]| parse(&args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>());
        assert!(parsed(&["--repeat", "9"]).is_err());
        assert!(parsed(&["--repeat", "10"]).is_err());
        assert_eq!(parsed(&[]), Ok(None));
        assert_eq!(parsed(&["--slow"]), Ok(Some(Slow { repeat: 10 })));
        assert_eq!(
            parsed(&["--repeat", "3", "--slow"]),
            Ok(Some(Slow { repeat: 3 }))
        );
    }
}
