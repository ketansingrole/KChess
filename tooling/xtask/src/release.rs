use kchess_delta::notes::{self, FILE as NOTES, NEXT, NEXT_README, UNRELEASED};
use kchess_delta::{Asset, Version};

use crate::util::{Result, output, root, run, say, version, workspace_version};

const LOCKED: [&str; 2] = ["Cargo.toml", crate::hack::FUZZ];

pub fn next_version(tags: &[&str], year: u32, month: u32) -> Result<Version> {
    let first = Version {
        year,
        month,
        counter: 0,
    };
    let mut latest: Option<Version> = None;
    for tag in tags {
        let Some(version) = Version::of_release_tag(tag) else {
            continue;
        };
        if (version.year, version.month) > (year, month) {
            return Err(format!(
                "Tag {tag} is ahead of the current UTC month. Check the clock and tags before releasing."
            ));
        }
        if version >= first {
            latest = latest.max(Some(version));
        }
    }
    Ok(latest.map_or(first, Version::next))
}

fn utc_date() -> (u32, u32, u32) {
    let (year, month, day) = crate::util::civil_date(crate::util::unix_now());
    (year as u32, month as u32, day as u32)
}

pub fn date_notes(notes: &str, version: &str, date: &str) -> Result<String> {
    let unreleased = format!("## {UNRELEASED}");
    let heading_line = format!("\n{unreleased}\n");
    let split = notes.split_once(&heading_line);
    let empty = notes::section(notes, UNRELEASED).is_none_or(|section| section.items().is_empty());
    let Some((head, rest)) = split.filter(|_| !empty) else {
        return Err(format!(
            "{NOTES} has nothing under {unreleased}, and {NEXT} no items. Write what this \
             release brings: a file in {NEXT} for each item, named <name>.added.md, \
             .changed.md or .fixed.md, then run release-version again."
        ));
    };
    if notes::section(notes, UNRELEASED)
        .is_some_and(|section| section.grouped() && section.summary().is_none())
    {
        return Err(format!(
            "{NOTES} has no summary under {unreleased}. Write two or three sentences there on \
             what this release is about, then run release-version again."
        ));
    }
    if let Some(section) = notes::section(notes, UNRELEASED) {
        crate::store_notes::summary_for_the_store(&section)?;
    }
    if notes::section(notes, version).is_some() {
        return Err(format!("{NOTES} already has a section for {version}."));
    }
    Ok(format!(
        "{head}{heading_line}\n## {version} ({date})\n{rest}"
    ))
}

fn next_items() -> Result<Vec<(String, String)>> {
    let mut items = Vec::new();
    for entry in std::fs::read_dir(root().join(NEXT)).map_err(|cause| cause.to_string())? {
        let entry = entry.map_err(|cause| cause.to_string())?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_next_item(&name) {
            continue;
        }
        let text = std::fs::read_to_string(entry.path()).map_err(|cause| cause.to_string())?;
        items.push((name, text));
    }
    Ok(items)
}

fn is_next_item(name: &str) -> bool {
    let hidden = name.starts_with('.');
    name != NEXT_README && !hidden
}

pub fn release_notes(notes: &str, version: &str) -> Option<String> {
    let body = notes::section(notes, version)?.body();
    (!body.is_empty()).then_some(body)
}

pub fn with_version(manifest: &str, next: &str) -> Result<String> {
    let current = workspace_version(manifest).ok_or("Cargo.toml has no workspace version.")?;
    let from = format!("version = \"{current}\"");
    let (head, tail) = manifest
        .split_once("[workspace.package]")
        .ok_or("Cargo.toml has no [workspace.package].")?;
    let tail = tail.replacen(&from, &format!("version = \"{next}\""), 1);
    Ok(format!("{head}[workspace.package]{tail}"))
}

pub fn next() -> Result {
    if run("git", &["fetch", "origin", "--tags", "--quiet"]).is_err() {
        return Err(
            "Could not fetch release tags from origin. Version was not changed; restore access and retry."
                .into(),
        );
    }
    let tags = output("git", &["tag", "--list"])?;
    let latest = tags
        .lines()
        .filter_map(|tag| Some((Version::of_release_tag(tag)?, tag)))
        .max();
    if let Some((_, tag)) = latest {
        crate::upgrades::verify(tag)?;
    }
    let (year, month, day) = utc_date();
    let next = next_version(&tags.lines().collect::<Vec<_>>(), year, month)?.to_string();
    let notes_path = root().join(NOTES);
    let notes = std::fs::read_to_string(&notes_path).map_err(|cause| cause.to_string())?;
    let items = next_items()?;
    let named: Vec<(&str, &str)> = items
        .iter()
        .map(|(name, text)| (name.as_str(), text.as_str()))
        .collect();
    let notes = notes::with_next(&notes, &named).map_err(|problems| problems.join("\n"))?;
    let notes = date_notes(&notes, &next, &format!("{year}-{month:02}-{day:02}"))?;
    let path = root().join("Cargo.toml");
    let manifest = std::fs::read_to_string(&path).map_err(|cause| cause.to_string())?;
    std::fs::write(&path, with_version(&manifest, &next)?).map_err(|cause| cause.to_string())?;
    std::fs::write(&notes_path, notes).map_err(|cause| cause.to_string())?;
    for (name, _) in &items {
        std::fs::remove_file(root().join(NEXT).join(name)).map_err(|cause| cause.to_string())?;
    }
    for manifest in LOCKED {
        run(
            "cargo",
            &[
                "update",
                "--workspace",
                "--offline",
                "--manifest-path",
                manifest,
            ],
        )?;
    }
    say(&format!(
        "Cargo.toml is now {next}. Review and stage Cargo.toml, Cargo.lock, fuzz/Cargo.lock, {NOTES} and the items\n\
         deleted from {NEXT}, run `cargo xtask check`,\n\
         then commit the release change to main. The tag must be v{next}, pointing at that commit on\n\
         origin/main with green CI. Pushing the tag creates a draft release; publishing is separate."
    ));
    Ok(())
}

fn lock_names_version(lock: &str, version: &str) -> bool {
    let mut lines = lock.lines();
    let wanted = format!("version = \"{version}\"");
    while let Some(line) = lines.next() {
        if line == "name = \"kchess-gpui\"" {
            return lines.next() == Some(wanted.as_str());
        }
    }
    false
}

pub fn verify() -> Result {
    let version = version()?;
    let lock =
        std::fs::read_to_string(root().join("Cargo.lock")).map_err(|cause| cause.to_string())?;
    let notes = std::fs::read_to_string(root().join(NOTES)).map_err(|cause| cause.to_string())?;
    metadata(&version, &lock, &notes, tag_build().as_deref())?;
    say(&format!("Release metadata verified: v{version}"));
    Ok(())
}

fn metadata(version: &str, lock: &str, notes: &str, tag: Option<&str>) -> Result {
    Version::parse(version).ok_or_else(|| {
        format!(
            "Invalid release version {version}: use YEAR.MONTH.COUNTER, without zero padding (e.g. 2026.10.0)."
        )
    })?;
    if !lock_names_version(lock, version) {
        return Err(
            "Cargo.lock does not match the workspace version. Run `cargo update --workspace`."
                .into(),
        );
    }
    if notes::section(notes, version).is_none() {
        return Err(format!(
            "{NOTES} has no `## {version} (date)` section, so the app would show this release \
             with no notes. `cargo xtask release-version` writes it from `## {UNRELEASED}`."
        ));
    }
    if let Some(problem) = notes::problems(notes).into_iter().next() {
        return Err(format!("{NOTES}: {problem}"));
    }
    crate::store_notes::plain(&release_notes(notes, version).unwrap_or_default())?;
    if let Some(tag) = tag
        && tag != format!("v{version}")
    {
        return Err(format!("Tag {tag} must be exactly v{version}."));
    }
    Ok(())
}

fn tag_build() -> Option<String> {
    tag_of(&std::env::var("GITHUB_REF").ok()?).map(str::to_string)
}

fn tag_of(reference: &str) -> Option<&str> {
    reference.strip_prefix("refs/tags/")
}

fn needs_ci(in_actions: bool, tag: Option<&str>) -> bool {
    !in_actions || tag.is_some()
}

fn pushed_tag<'a>(event: Option<&str>, reference: Option<&'a str>) -> Option<&'a str> {
    reference.and_then(tag_of).filter(|_| event == Some("push"))
}

pub fn tag_version(tag: &str) -> Result<&str> {
    Version::of_release_tag(tag)
        .and(tag.strip_prefix('v'))
        .ok_or_else(|| format!("The release tag {tag:?} must be v and a release version."))
}

pub fn verify_release(for_artifacts: bool) -> Result {
    verify()?;
    if !needs_ci(
        std::env::var_os("GITHUB_ACTIONS").is_some(),
        tag_build().as_deref(),
    ) {
        say("Not a tag: CI is not required for a manual Release build.");
        return Ok(());
    }
    crate::update_key::require_public_key()?;
    let commit = output("git", &["rev-parse", "HEAD"])?.trim().to_string();
    let repo = crate::util::repository();
    let run = output(
        "gh",
        &[
            "run",
            "list",
            "--repo",
            &repo,
            "--workflow",
            "ci.yml",
            "--branch",
            "main",
            "--commit",
            &commit,
            "--event",
            "push",
            "--limit",
            "1",
            "--json",
            "databaseId,status,conclusion",
            "-q",
            ".[]|\"\\(.databaseId)\\t\\(.status)\\t\\(.conclusion)\"",
        ],
    )?;
    let id = run
        .split('\t')
        .next()
        .unwrap_or_default()
        .trim()
        .to_string();
    let jobs = if id.is_empty() {
        String::new()
    } else {
        output(
            "gh",
            &[
                "run",
                "view",
                &id,
                "--repo",
                &repo,
                "--json",
                "jobs",
                "-q",
                ".jobs[]|\"\\(.conclusion)\\t\\(.name)\"",
            ],
        )?
    };
    ci_verdict(&commit, &run, &jobs)?;
    say(&format!("CI passed every job for {commit}."));
    if for_artifacts {
        let id = id
            .parse::<u64>()
            .map_err(|cause| format!("Invalid CI run ID: {cause}"))?;
        export_artifact_run(&repo, id)?;
    }
    Ok(())
}

fn export_artifact_run(repo: &str, id: u64) -> Result {
    use std::io::Write as _;

    let names = output(
        "gh",
        &[
            "api",
            "--paginate",
            &format!("repos/{repo}/actions/runs/{id}/artifacts?per_page=100"),
            "--jq",
            ".artifacts[] | select(.expired == false) | .name",
        ],
    )?;
    if !has_release_binaries(&names) {
        say("CI's release executables are unavailable. Packaging will build from source.");
        return Ok(());
    }
    let path = std::env::var_os("GITHUB_OUTPUT").ok_or("GITHUB_OUTPUT is not set.")?;
    let mut out = std::fs::OpenOptions::new()
        .append(true)
        .open(path)
        .map_err(|cause| format!("Could not open GITHUB_OUTPUT: {cause}"))?;
    writeln!(out, "ci-run={id}")
        .map_err(|cause| format!("Could not write GITHUB_OUTPUT: {cause}"))?;
    say(&format!("Using release executables from CI run {id}."));
    Ok(())
}

fn has_release_binaries(names: &str) -> bool {
    [
        "release-binaries-Linux",
        "release-binaries-macOS",
        "release-binaries-Windows",
    ]
    .iter()
    .all(|name| names.lines().any(|line| line == *name))
}

const NOT_ON_RELEASE_COMMITS: [&str; 2] = ["package-cache", "report"];

fn not_on_release_commits(name: &str) -> bool {
    let job = name.split(" (").next().unwrap_or(name);
    NOT_ON_RELEASE_COMMITS.contains(&job)
}

pub fn ci_verdict(commit: &str, run: &str, jobs: &str) -> Result {
    let fields: Vec<&str> = run.trim().split('\t').collect();
    let [_, status, conclusion] = fields.as_slice() else {
        return Err(format!(
            "CI has not run for {commit}: push it to main and wait for CI."
        ));
    };
    if *status != "completed" {
        return Err(format!("CI for {commit} is still {status}."));
    }
    if *conclusion != "success" {
        return Err(format!(
            "CI for {commit} ended {conclusion}; a later push cancels it, so re-run it."
        ));
    }
    let not_run: Vec<&str> = jobs
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(conclusion, name)| {
            *conclusion != "success" && !(*conclusion == "skipped" && not_on_release_commits(name))
        })
        .map(|(_, name)| name)
        .collect();
    if !not_run.is_empty() {
        return Err(format!(
            "CI for {commit} did not run and pass: {}. A release commit changes Cargo.toml, which runs them.",
            not_run.join(", ")
        ));
    }
    Ok(())
}

pub fn attach_draft(dir: &std::path::Path) -> Result {
    let event = std::env::var("GITHUB_EVENT_NAME").ok();
    let reference = std::env::var("GITHUB_REF").ok();
    let Some(tag) = pushed_tag(event.as_deref(), reference.as_deref()).map(str::to_string) else {
        return Err(
            "Draft releases may only be attached by a tag-push workflow, never a manual build."
                .into(),
        );
    };
    let version = tag_version(&tag)?;
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .map_err(|cause| cause.to_string())?
        .flatten()
        .map(|entry| entry.path().to_string_lossy().to_string())
        .collect();
    files.sort();
    if files.is_empty() {
        return Err("No release assets were provided.".into());
    }
    if let Some(store) = files.iter().find(|file| is_app_store_package(file)) {
        return Err(format!(
            "{store} is the App Store package; it goes to App Store Connect, not a GitHub release."
        ));
    }
    let listed = output(
        "gh",
        &[
            "release",
            "list",
            "--limit",
            "1000",
            "--json",
            "tagName,isDraft",
        ],
    )?;
    let releases: serde_json::Value =
        serde_json::from_str(&listed).map_err(|_| "Could not verify existing releases.")?;
    let existing = releases
        .as_array()
        .ok_or("Could not verify existing releases.")?
        .iter()
        .find(|release| release["tagName"] == tag.as_str());
    let file_args: Vec<&str> = files.iter().map(String::as_str).collect();
    match existing {
        Some(release) if release["isDraft"] != true => Err(format!(
            "Release {tag} is already published. Advance the version and create a new tag; its assets will not be overwritten."
        )),
        Some(_) => {
            let mut args = vec!["release", "upload", tag.as_str()];
            args.extend(&file_args);
            args.push("--clobber");
            run("gh", &args)?;
            let uploaded: Vec<String> = files
                .iter()
                .filter_map(|file| std::path::Path::new(file).file_name())
                .map(|name| name.to_string_lossy().to_string())
                .collect();
            let view = output("gh", &["release", "view", &tag, "--json", "assets"])?;
            let assets: serde_json::Value =
                serde_json::from_str(&view).map_err(|cause| cause.to_string())?;
            for asset in assets["assets"]
                .as_array()
                .ok_or("Could not list the draft release assets.")?
            {
                let name = asset["name"].as_str().unwrap_or_default();
                if !uploaded.iter().any(|kept| kept == name) {
                    run("gh", &["release", "delete-asset", &tag, name, "--yes"])?;
                }
            }
            Ok(())
        }
        None => {
            let title = format!("KChess {version}");
            let notes = std::fs::read_to_string(root().join(NOTES))
                .ok()
                .and_then(|notes| release_notes(&notes, version))
                .ok_or_else(|| format!("{NOTES} has no notes for {tag}."))?;
            run("gh", &draft_args(&tag, &file_args, &notes, &title))
        }
    }
}

fn draft_args<'a>(tag: &'a str, files: &[&'a str], notes: &'a str, title: &'a str) -> Vec<&'a str> {
    let mut args = vec!["release", "create", tag];
    args.extend(files);
    args.extend([
        "--verify-tag",
        "--draft",
        "--notes",
        notes,
        "--generate-notes",
        "--title",
        title,
    ]);
    args
}

fn is_app_store_package(file: &str) -> bool {
    file.ends_with(".pkg")
}

pub fn verify_snap(tag: &str, checksums: &str, digest: &str) -> Result<String> {
    let name = Asset::Snap.released(tag_version(tag)?);
    if crate::sums::listed(checksums, &name) != [digest] {
        return Err("Snap checksum is missing, ambiguous or incorrect.".into());
    }
    Ok(name)
}

pub fn download_snap() -> Result {
    let tag = std::env::var("RELEASE_TAG").unwrap_or_default();
    let name = Asset::Snap.released(tag_version(&tag)?);
    let latest: serde_json::Value = serde_json::from_str(&output(
        "gh",
        &[
            "api",
            &format!("repos/{}/releases/latest", crate::util::repository()),
        ],
    )?)
    .map_err(|cause| cause.to_string())?;
    if latest["tag_name"] != tag.as_str() {
        return Err("Refusing to publish an older release over latest/stable.".into());
    }
    run(
        "gh",
        &[
            "release",
            "download",
            &tag,
            "--pattern",
            &name,
            "--pattern",
            crate::sums::FILE,
            "--dir",
            "packages",
        ],
    )?;
    let checksums = std::fs::read_to_string(root().join("packages").join(crate::sums::FILE))
        .map_err(|cause| cause.to_string())?;
    let digest = crate::sums::file(&root().join("packages").join(&name))?;
    verify_snap(&tag, &checksums, &digest).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_version_updates_every_lock() {
        let tracked = output("git", &["ls-files", "*Cargo.lock"]).unwrap();
        let mut locks: Vec<&str> = tracked.lines().collect();
        locks.sort_unstable();
        let mut updated: Vec<String> = LOCKED
            .iter()
            .map(|manifest| manifest.replace("Cargo.toml", "Cargo.lock"))
            .collect();
        updated.sort_unstable();
        assert_eq!(locks, updated);
    }

    #[test]
    fn a_draft_release_credits_contributors_after_the_players_notes() {
        let args = draft_args("v2026.12.0", &["a.dmg"], "Notes.", "KChess 2026.12.0");
        assert!(args.contains(&"--generate-notes"));
        assert_eq!(
            args.iter()
                .position(|arg| *arg == "--notes")
                .map(|at| args[at + 1]),
            Some("Notes.")
        );
        let config = std::fs::read_to_string(root().join(".github/release.yml")).unwrap();
        let config = &yaml_rust2::YamlLoader::load_from_str(&config).unwrap()[0];
        let excluded = config["changelog"]["exclude"]["authors"].as_vec().unwrap();
        assert!(
            excluded
                .iter()
                .any(|author| author.as_str() == Some("ketansingrole"))
        );
    }

    #[test]
    fn a_snap_is_published_only_with_its_one_checksum() {
        let name = "KChess-2026.10.16-linux-amd64.snap";
        let (abc, def) = ("a".repeat(64), "d".repeat(64));
        let sums = format!("{abc}  {name}\n{def}  other.deb\n");
        assert_eq!(verify_snap("v2026.10.16", &sums, &abc).unwrap(), name);
        assert!(verify_snap("v2026.10.16", &sums, &def).is_err());
        assert!(verify_snap("v2026.10.16", &format!("{sums}{abc}  {name}\n"), &abc).is_err());
        assert!(verify_snap("2026.10.16", &sums, &abc).is_err());
    }

    #[test]
    fn the_jobs_release_commits_skip_are_cis() {
        let workflow = std::fs::read_to_string(root().join(".github/workflows/ci.yml")).unwrap();
        let mut job = "";
        let mut skipped = Vec::new();
        for line in workflow.lines().skip_while(|line| *line != "jobs:") {
            if let Some(name) = line.strip_prefix("  ").and_then(|l| l.strip_suffix(':')) {
                if !name.starts_with(' ') && !name.starts_with('#') {
                    job = name;
                }
            } else if let Some(condition) = line.strip_prefix("    if: ")
                && ((condition.contains("github.event_name == 'schedule'")
                    && !condition.contains("||"))
                    || condition.starts_with("needs.changes.outputs.packaging != 'true' && "))
            {
                skipped.push(job);
            }
        }
        skipped.sort_unstable();
        let mut listed = NOT_ON_RELEASE_COMMITS.to_vec();
        listed.sort_unstable();
        assert_eq!(skipped, listed);
    }
}
