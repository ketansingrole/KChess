use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::util::file_names;

const STAMP_BEFORE_SESSION_AT_MOST: Duration = Duration::from_secs(60);
const CLOCK_SKEW: Duration = Duration::from_secs(1);
pub const LEFT_BEHIND: Duration = Duration::from_secs(7 * 24 * 60 * 60);

pub type Targets = HashMap<String, HashSet<String>>;

#[derive(Debug, Clone, PartialEq)]
pub struct Unit {
    pub folder: String,
    pub package: String,
    pub build_run: bool,
    pub identity: String,
    pub target: String,
    pub stem: String,
    pub krate: String,
    pub fingerprint: Option<u64>,
    pub dependencies: Vec<(String, u64)>,
    pub invoked: Option<SystemTime>,
}

#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub paths: Vec<PathBuf>,
    pub units: usize,
    pub bytes: u64,
}

pub fn hash_of(file: &str) -> Option<&str> {
    let stem = file.split('.').next()?;
    let hash = stem.rsplit_once('-')?.1;
    (hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some(hash)
}

pub fn mode(outputs: &[&str]) -> &'static str {
    if outputs
        .iter()
        .any(|name| !name.ends_with(".d") && !name.ends_with(".rmeta") && !name.ends_with(".o"))
    {
        "build"
    } else if outputs.iter().any(|name| name.ends_with(".rmeta")) {
        "check"
    } else {
        "other"
    }
}

pub fn crate_of(stem: &str) -> String {
    let stem = stem.strip_prefix("test-").unwrap_or(stem);
    let name = [
        "integration-test-",
        "build-script-",
        "example-",
        "bench-",
        "lib-",
        "bin-",
    ]
    .iter()
    .find_map(|kind| stem.strip_prefix(kind))
    .unwrap_or(stem);
    name.replace('-', "_")
}

pub fn unit(
    folder: &str,
    stem: &str,
    json: &str,
    own: Option<&str>,
    mode: &str,
    invoked: Option<SystemTime>,
) -> Option<Unit> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let package = folder.rsplit_once('-')?.0;
    let field = |name: &str| value.get(name).map(ToString::to_string).unwrap_or_default();
    let dependencies = value
        .get("deps")?
        .as_array()?
        .iter()
        .filter_map(|dependency| {
            Some((
                dependency.get(1)?.as_str()?.to_string(),
                dependency.get(3)?.as_u64()?,
            ))
        })
        .collect();
    let compile_kind = field("compile_kind");
    Some(Unit {
        folder: folder.to_string(),
        package: package.to_string(),
        build_run: stem.starts_with("run-build-script-"),
        identity: [
            package,
            stem,
            mode,
            &field("features"),
            &field("rustflags"),
            &field("config"),
            &compile_kind,
        ]
        .join(" "),
        target: [package, stem, mode, &compile_kind].join(" "),
        stem: stem.to_string(),
        krate: crate_of(stem),
        fingerprint: own.and_then(fingerprint),
        dependencies,
        invoked,
    })
}

pub fn fingerprint(hex: &str) -> Option<u64> {
    let hex = hex.trim();
    if hex.len() != 16 || !hex.is_ascii() {
        return None;
    }
    let mut bytes = [0; 8];
    for (at, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * at..2 * at + 2], 16).ok()?;
    }
    Some(u64::from_le_bytes(bytes))
}

pub fn current(units: &[Unit], removed: impl Fn(&Unit) -> bool) -> HashSet<usize> {
    let mut dependents: HashMap<u64, Vec<usize>> = HashMap::new();
    let mut latest: HashMap<&str, Option<SystemTime>> = HashMap::new();
    for (index, unit) in units.iter().enumerate() {
        for (_, dependency) in &unit.dependencies {
            dependents.entry(*dependency).or_default().push(index);
        }
        let entry = latest.entry(&unit.target).or_insert(unit.invoked);
        *entry = (*entry).max(unit.invoked);
    }
    let mut on_their_own = Vec::new();
    for (index, unit) in units.iter().enumerate() {
        let users = unit
            .fingerprint
            .and_then(|own| dependents.get(&own))
            .map(Vec::as_slice)
            .unwrap_or_default();
        let on_its_own = users.iter().all(|user| units[*user].invoked < unit.invoked);
        if on_its_own {
            on_their_own.push(index);
        }
    }
    let mut newest: HashMap<&str, Option<SystemTime>> = HashMap::new();
    for index in &on_their_own {
        let unit = &units[*index];
        let entry = newest.entry(&unit.identity).or_insert(unit.invoked);
        *entry = (*entry).max(unit.invoked);
    }
    let mut by_fingerprint: HashMap<u64, Vec<usize>> = HashMap::new();
    for (index, unit) in units.iter().enumerate() {
        if let Some(own) = unit.fingerprint {
            by_fingerprint.entry(own).or_default().push(index);
        }
    }
    let left_behind = |unit: &Unit| {
        let latest = latest.get(unit.target.as_str()).copied().flatten();
        unit.invoked.zip(latest).is_some_and(|(built, latest)| {
            latest
                .duration_since(built)
                .is_ok_and(|gap| gap > LEFT_BEHIND)
        })
    };
    let mut live: HashSet<usize> = HashSet::new();
    let mut stack: Vec<usize> = on_their_own
        .into_iter()
        .filter(|index| {
            let unit = &units[*index];
            newest.get(unit.identity.as_str()) == Some(&unit.invoked)
                && !left_behind(unit)
                && !removed(unit)
        })
        .collect();
    while let Some(index) = stack.pop() {
        if !live.insert(index) {
            continue;
        }
        let unit = &units[index];
        for (name, dependency) in &unit.dependencies {
            match by_fingerprint.get(dependency) {
                Some(found) => stack.extend(found),
                None => stack.extend(units.iter().enumerate().filter_map(|(other, candidate)| {
                    let may_be = if name == "build_script_build" {
                        candidate.build_run && candidate.package == unit.package
                    } else {
                        !candidate.build_run && candidate.krate == *name
                    };
                    let since = candidate.invoked.is_none() || candidate.invoked >= unit.invoked;
                    (may_be && since).then_some(other)
                })),
            }
        }
    }
    live
}

pub fn droppable(stem: &str) -> Option<&str> {
    let stem = stem.strip_prefix("test-").unwrap_or(stem);
    ["integration-test-", "example-", "bench-", "bin-"]
        .iter()
        .find_map(|kind| stem.strip_prefix(kind))
}

pub fn removed(unit: &Unit, targets: &Targets) -> bool {
    targets
        .get(&unit.package)
        .is_some_and(|names| droppable(&unit.stem).is_some_and(|name| !names.contains(name)))
}

pub fn targets_of(metadata: &str) -> Option<Targets> {
    let value: serde_json::Value = serde_json::from_str(metadata).ok()?;
    value
        .get("packages")?
        .as_array()?
        .iter()
        .map(|package| {
            let names = package
                .get("targets")?
                .as_array()?
                .iter()
                .map(|target| Some(target.get("name")?.as_str()?.to_string()))
                .collect::<Option<HashSet<String>>>()?;
            Some((package.get("name")?.as_str()?.to_string(), names))
        })
        .collect()
}

pub fn workspace_targets(workspace: &Path) -> Option<Targets> {
    let output = std::process::Command::new("cargo")
        .args([
            "metadata",
            "--no-deps",
            "--offline",
            "--format-version",
            "1",
        ])
        .arg("--manifest-path")
        .arg(workspace.join("Cargo.toml"))
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    targets_of(&String::from_utf8_lossy(&output.stdout))
}

pub fn session_start(name: &str) -> Option<SystemTime> {
    let start = name.strip_prefix("s-")?.split('-').next()?;
    let micros = u64::from_str_radix(start, 36).ok()?;
    UNIX_EPOCH.checked_add(Duration::from_micros(micros))
}

pub fn cache_superseded(
    krate: &str,
    start: SystemTime,
    units: &[Unit],
    live: &HashSet<usize>,
) -> bool {
    let mut starters = units.iter().enumerate().filter(|(_, unit)| {
        unit.krate == krate
            && unit.invoked.is_some_and(|invoked| {
                invoked <= start + CLOCK_SKEW
                    && start
                        .duration_since(invoked)
                        .map_or(true, |gap| gap <= STAMP_BEFORE_SESSION_AT_MOST)
            })
    });
    let first = starters.next();
    first.is_some_and(|(index, _)| !live.contains(&index))
        && starters.all(|(index, _)| !live.contains(&index))
}

#[derive(Debug)]
struct Found {
    folder: String,
    fingerprint: PathBuf,
    outputs: Vec<String>,
    paths: Vec<PathBuf>,
}

fn flat(profile: &Path) -> Vec<Found> {
    let files: Vec<(PathBuf, String)> = ["deps", "examples"]
        .iter()
        .flat_map(|folder| {
            let folder = profile.join(folder);
            file_names(&folder)
                .into_iter()
                .map(move |name| (folder.clone(), name))
        })
        .collect();
    let mut by_hash: HashMap<&str, Vec<&(PathBuf, String)>> = HashMap::new();
    for file in &files {
        if let Some(hash) = hash_of(&file.1) {
            by_hash.entry(hash).or_default().push(file);
        }
    }
    file_names(&profile.join(".fingerprint"))
        .into_iter()
        .map(|folder| {
            let hash = folder.rsplit('-').next().unwrap_or_default();
            let mine = by_hash.get(hash).map(Vec::as_slice).unwrap_or_default();
            let fingerprint = profile.join(".fingerprint").join(&folder);
            let mut paths = vec![fingerprint.clone()];
            let build = profile.join("build").join(&folder);
            if build.exists() {
                paths.push(build);
            }
            paths.extend(mine.iter().map(|(at, name)| at.join(name)));
            Found {
                outputs: mine.iter().map(|(_, name)| name.clone()).collect(),
                fingerprint,
                paths,
                folder,
            }
        })
        .collect()
}

fn nested(profile: &Path) -> Vec<Found> {
    let build = profile.join("build");
    file_names(&build)
        .into_iter()
        .flat_map(|package| {
            let folder = build.join(&package);
            file_names(&folder).into_iter().filter_map(move |hash| {
                let unit = folder.join(&hash);
                let fingerprint = unit.join("fingerprint");
                if !fingerprint.is_dir() {
                    return None;
                }
                let outputs = if unit.join("run").is_dir() {
                    Vec::new()
                } else {
                    file_names(&unit.join("out"))
                };
                Some(Found {
                    folder: format!("{package}-{hash}"),
                    fingerprint,
                    outputs,
                    paths: vec![unit],
                })
            })
        })
        .collect()
}

pub fn plan(profile: &Path, targets: Option<&Targets>) -> Plan {
    let found: Vec<Found> = flat(profile).into_iter().chain(nested(profile)).collect();
    let mut units = Vec::new();
    let mut units_by_place: Vec<Vec<usize>> = vec![Vec::new(); found.len()];
    let mut unreadable = HashSet::new();
    for (index, place) in found.iter().enumerate() {
        let invoked = crate::util::modified(&place.fingerprint.join("invoked.timestamp"));
        let outputs: Vec<&str> = place.outputs.iter().map(String::as_str).collect();
        let mode = mode(&outputs);
        let stems = file_names(&place.fingerprint);
        for json in stems.iter().filter(|name| name.ends_with(".json")) {
            let stem = json.trim_end_matches(".json");
            let read = std::fs::read_to_string(place.fingerprint.join(json)).ok();
            let own = std::fs::read_to_string(place.fingerprint.join(stem)).ok();
            match read
                .and_then(|text| unit(&place.folder, stem, &text, own.as_deref(), mode, invoked))
            {
                Some(unit) => {
                    units_by_place[index].push(units.len());
                    units.push(unit);
                }
                None => {
                    unreadable.insert(index);
                }
            }
        }
    }
    let live = current(&units, |unit| {
        targets.is_some_and(|targets| removed(unit, targets))
    });
    let stale: Vec<usize> = (0..found.len())
        .filter(|index| !unreadable.contains(index) && !units_by_place[*index].is_empty())
        .filter(|index| {
            units_by_place[*index]
                .iter()
                .all(|unit| !live.contains(unit))
        })
        .collect();
    let mut plan = Plan {
        units: stale.len(),
        ..Plan::default()
    };
    let mut add = |path: PathBuf| {
        plan.bytes += size(&path);
        plan.paths.push(path);
    };
    for cache in file_names(&profile.join("incremental")) {
        let Some((krate, _)) = cache.rsplit_once('-') else {
            continue;
        };
        let path = profile.join("incremental").join(&cache);
        let start = file_names(&path)
            .iter()
            .filter_map(|session| session_start(session))
            .max();
        if start.is_some_and(|start| cache_superseded(krate, start, &units, &live)) {
            add(path);
        }
    }
    for index in stale {
        for path in &found[index].paths {
            add(path.clone());
        }
    }
    plan
}

pub fn delete(plan: &Plan) -> u64 {
    let mut deleted = 0;
    for path in &plan.paths {
        let size = size(path);
        let gone = if path.is_dir() {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path)
        };
        if gone.is_ok() {
            deleted += size;
        }
    }
    deleted
}

fn size(path: &Path) -> u64 {
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return 0;
    };
    if !metadata.is_dir() {
        return metadata.len();
    }
    std::fs::read_dir(path)
        .map(|entries| entries.flatten().map(|entry| size(&entry.path())).sum())
        .unwrap_or_default()
}
