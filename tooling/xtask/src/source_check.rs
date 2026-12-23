use std::io::Write as _;
use std::process::{Command, Stdio};

use sha2::{Digest as _, Sha256};

use crate::pinned::shipped::SHIPPED;
use crate::util::{Result, civil_date, say, unix_now};

pub(crate) use kchess_upstream::sources;

use sources::Source;

const MAX_SECONDS: u32 = 60;
const CONNECT_SECONDS: u32 = 20;
const MAX_ANSWER: u64 = 8 * 1024 * 1024;
const USER_AGENT: &str = concat!(
    "KChess-source-check/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/ketansingrole/KChess)"
);
const SILENT_MONTHS: i64 = 3;
const LICHESS_PLAYER: &str = "thibault";
const CHESSCOM_PLAYER: &str = "hikaru";
const VOSK_MODEL_BYTES: u64 = 41_205_931;
const MIN_PUZZLE_BYTES: u64 = 100 * 1024 * 1024;
const TABLES: [&str; 2] = ["KQvK.rtbw", "KQvK.rtbz"];

const ZSTD: [u8; 4] = [0x28, 0xB5, 0x2F, 0xFD];
const ZSTD_SKIPPABLE: [u8; 4] = [0x50, 0x2A, 0x4D, 0x18];
const ZIP: [u8; 4] = *b"PK\x03\x04";

fn is_zstd(bytes: &[u8]) -> bool {
    let skippable =
        bytes.len() >= 4 && bytes[0] & 0xF0 == 0x50 && bytes[1..4] == ZSTD_SKIPPABLE[1..];
    bytes.starts_with(&ZSTD) || skippable
}

fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(&ZIP)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub url: String,
    pub range: Option<u64>,
    pub accept: Option<&'static str>,
}

impl Request {
    fn get(url: impl Into<String>) -> Request {
        Request {
            url: url.into(),
            range: None,
            accept: None,
        }
    }

    fn head(url: impl Into<String>, bytes: u64) -> Request {
        Request {
            range: Some(bytes),
            ..Request::get(url)
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub body: Vec<u8>,
    pub total: Option<u64>,
}

impl Answer {
    fn text(&self, url: &str) -> Result<&str> {
        std::str::from_utf8(&self.body).map_err(|_| format!("{url} answered with no text"))
    }
}

pub type Fetch<'a> = dyn FnMut(&Request) -> Result<Answer> + 'a;

type Found = Result<String>;

#[derive(Clone, Copy)]
struct Known<'a> {
    today: (i64, u32),
    tables: &'a str,
}

type Check = fn(&mut Fetch, &Known) -> Found;

fn check_of(source: &Source) -> Option<Check> {
    let check: Check = match source.url {
        url if url == sources::LICHESS_BROADCAST.url => |fetch, known| {
            archive(
                fetch,
                &sources::LICHESS_BROADCAST,
                "lichess_db_broadcast_",
                known.today,
            )
        },
        url if url == sources::LICHESS_STANDARD.url => |fetch, known| {
            archive(
                fetch,
                &sources::LICHESS_STANDARD,
                "lichess_db_standard_rated_",
                known.today,
            )
        },
        url if url == sources::LICHESS_PUZZLES.url => |fetch, _| puzzles(fetch),
        url if url == sources::LICHESS.url => |fetch, _| lichess_games(fetch),
        url if url == sources::TCEC.url => |fetch, _| tcec(fetch),
        url if url == sources::STOCKFISH.url => |fetch, _| stockfish(fetch),
        url if url == sources::VOSK_MODEL.url => |fetch, _| vosk_model(fetch),
        url if url == sources::HUMAN_MODEL.url => |fetch, _| human_model(fetch),
        url if url == sources::SYZYGY.url => |fetch, known| syzygy(fetch, known.tables),
        url if url == sources::CHESSCOM.url => |fetch, _| chesscom_games(fetch),
        _ => return None,
    };
    Some(check)
}

fn listed_months(list: &str, archive: &str, prefix: &str) -> Vec<String> {
    let mut months: Vec<String> = list
        .lines()
        .filter_map(|line| month_of(line.trim().strip_prefix(archive)?, prefix))
        .map(str::to_string)
        .collect();
    months.sort_unstable_by(|a, b| b.cmp(a));
    months.dedup();
    months
}

fn month_of<'a>(file: &'a str, prefix: &str) -> Option<&'a str> {
    let month = file.strip_prefix(prefix)?.strip_suffix(".pgn.zst")?;
    let (year, number) = month.split_once('-')?;
    let digits = |part: &str, len| part.len() == len && part.bytes().all(|b| b.is_ascii_digit());
    let number_ok = digits(number, 2) && (1..=12).contains(&number.parse::<u32>().ok()?);
    (digits(year, 4) && number_ok).then_some(month)
}

fn summed(sums: &str) -> Vec<&str> {
    sums.lines()
        .filter_map(|line| {
            let (digest, file) = line.trim().split_once(char::is_whitespace)?;
            let valid = digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit());
            valid.then(|| file.trim_start().trim_start_matches('*'))
        })
        .collect()
}

fn months_before(month: &str, (year, number): (i64, u32)) -> Option<i64> {
    let (y, m) = month.split_once('-')?;
    let (y, m): (i64, i64) = (y.parse().ok()?, m.parse().ok()?);
    Some(year * 12 + i64::from(number) - (y * 12 + m))
}

fn magic(answer: &Answer, opens: fn(&[u8]) -> bool, what: &str, url: &str) -> Result {
    if opens(&answer.body) {
        Ok(())
    } else {
        Err(format!("{url} does not start as {what} does"))
    }
}

fn archive(fetch: &mut Fetch, source: &Source, prefix: &str, today: (i64, u32)) -> Found {
    let list_url = format!("{}list.txt", source.url);
    let list = fetch(&Request::get(&list_url))?;
    let months = listed_months(list.text(&list_url)?, source.url, prefix);
    let newest = months
        .first()
        .ok_or_else(|| format!("{list_url} names no {prefix}YYYY-MM.pgn.zst month"))?;
    let behind = months_before(newest, today).unwrap_or(i64::MAX);
    if behind >= SILENT_MONTHS {
        return Err(format!(
            "{list_url} has had no new month since {newest}, {behind} months ago"
        ));
    }
    let sums_url = format!("{}sha256sums.txt", source.url);
    let sums = fetch(&Request::get(&sums_url))?;
    let file = format!("{prefix}{newest}.pgn.zst");
    if !summed(sums.text(&sums_url)?).contains(&file.as_str()) {
        return Err(format!("{sums_url} has no SHA-256 for {file}"));
    }
    let url = format!("{}{file}", source.url);
    magic(
        &fetch(&Request::head(&url, 4))?,
        is_zstd,
        "a zstd file",
        &url,
    )?;
    Ok(format!("newest {newest} of {} months", months.len()))
}

fn puzzles(fetch: &mut Fetch) -> Found {
    let url = sources::LICHESS_PUZZLES.url;
    let answer = fetch(&Request::head(url, 4))?;
    magic(&answer, is_zstd, "a zstd file", url)?;
    match answer.total {
        Some(total) if total >= MIN_PUZZLE_BYTES => Ok(format!("{} MB", total / 1_000_000)),
        total => Err(format!(
            "{url} is {} bytes, far less than the puzzle database",
            total.map_or("an unknown number of".into(), |total| total.to_string())
        )),
    }
}

fn lichess_games(fetch: &mut Fetch) -> Found {
    let url = format!(
        "{}/api/games/user/{LICHESS_PLAYER}?max=1",
        sources::LICHESS.url
    );
    let answer = fetch(&Request {
        accept: Some("application/x-chess-pgn"),
        ..Request::get(&url)
    })?;
    let pgn = answer.text(&url)?;
    let site = format!("[Site \"{}/", sources::LICHESS.url);
    if pgn.contains("[Event \"") && pgn.contains(&site) {
        Ok(format!("{LICHESS_PLAYER}'s latest game"))
    } else {
        Err(format!("{url} answered with no Lichess game"))
    }
}

fn release(fetch: &mut Fetch, url: &str) -> Result<(String, Vec<serde_json::Value>)> {
    let answer = fetch(&Request::get(url))?;
    let release: serde_json::Value = serde_json::from_slice(&answer.body)
        .map_err(|_| format!("{url} answered with no GitHub release"))?;
    let tag = release["tag_name"]
        .as_str()
        .filter(|tag| !tag.is_empty())
        .ok_or_else(|| format!("{url} answered with no release tag"))?;
    let assets = release["assets"].as_array().cloned().unwrap_or_default();
    Ok((tag.to_string(), assets))
}

fn asset<'a>(
    assets: &'a [serde_json::Value],
    name: &str,
    downloads: &str,
    tag: &str,
) -> Option<&'a serde_json::Value> {
    let expected = format!("{downloads}{tag}/{name}");
    assets.iter().find(|asset| {
        asset["name"].as_str() == Some(name)
            && asset["browser_download_url"].as_str() == Some(expected.as_str())
    })
}

fn tcec(fetch: &mut Fetch) -> Found {
    let (tag, assets) = release(fetch, sources::TCEC.url)?;
    let name = sources::TCEC_ASSET;
    let zip = asset(&assets, name, sources::TCEC_DOWNLOADS, &tag)
        .ok_or_else(|| format!("TCEC's release {tag} has no {name}"))?;
    let digest = zip["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"));
    if !digest.is_some_and(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Err(format!("{name} of TCEC's release {tag} has no SHA-256"));
    }
    let url = format!("{}{tag}/{name}", sources::TCEC_DOWNLOADS);
    magic(&fetch(&Request::head(&url, 4))?, is_zip, "a zip", &url)?;
    Ok(format!("release {tag}"))
}

fn stockfish(fetch: &mut Fetch) -> Found {
    let (tag, assets) = release(fetch, sources::STOCKFISH.url)?;
    if !tag.starts_with("sf_") {
        return Err(format!(
            "Stockfish's latest release {tag} is no sf_ release"
        ));
    }
    let mut missing: Vec<&str> = SHIPPED
        .assets
        .iter()
        .map(|(_, _, name, _)| *name)
        .filter(|name| asset(&assets, name, sources::STOCKFISH_DOWNLOADS, &tag).is_none())
        .collect();
    missing.sort_unstable();
    missing.dedup();
    if !missing.is_empty() {
        return Err(format!(
            "Stockfish's latest release {tag} has no {}",
            missing.join(", ")
        ));
    }
    let pinned = format!("{}{}", sources::STOCKFISH_TAGS, SHIPPED.tag);
    let (found, _) = release(fetch, &pinned)?;
    if found != SHIPPED.tag {
        return Err(format!("{pinned} answered with release {found}"));
    }
    Ok(format!("latest {tag}, pinned {}", SHIPPED.tag))
}

fn vosk_model(fetch: &mut Fetch) -> Found {
    let url = sources::VOSK_MODEL.url;
    let answer = fetch(&Request::head(url, 4))?;
    magic(&answer, is_zip, "a zip", url)?;
    pinned_size(&answer, VOSK_MODEL_BYTES, url)
}

fn human_model(fetch: &mut Fetch) -> Found {
    let url = sources::HUMAN_MODEL.url;
    let answer = fetch(&Request::head(url, 4))?;
    pinned_size(&answer, kchess_upstream::human_model::BYTES, url)
}

fn pinned_size(answer: &Answer, bytes: u64, url: &str) -> Found {
    if answer.total == Some(bytes) {
        Ok(format!("{bytes} bytes"))
    } else {
        Err(format!(
            "{url} is {} bytes, not the pinned model's {bytes}",
            answer
                .total
                .map_or("an unknown number of".into(), |t| t.to_string())
        ))
    }
}

fn syzygy(fetch: &mut Fetch, tables: &str) -> Found {
    for name in TABLES {
        let (bytes, sha256) = tables
            .lines()
            .find_map(|line| {
                let mut parts = line.split_whitespace();
                (parts.next() == Some(name)).then(|| (parts.next(), parts.next()))
            })
            .and_then(|(bytes, sha256)| Some((bytes?.parse::<usize>().ok()?, sha256?)))
            .ok_or_else(|| format!("kchess-upstream's tablebases.txt does not pin {name}"))?;
        let folder = if name.ends_with(".rtbz") {
            "3-4-5-dtz"
        } else {
            "3-4-5-wdl"
        };
        let url = format!("{}/{folder}/{name}", sources::SYZYGY.url);
        let answer = fetch(&Request::get(&url))?;
        let found = kchess_delta::hex(&Sha256::digest(&answer.body));
        if answer.body.len() != bytes || found != sha256 {
            return Err(format!(
                "{url} is {} bytes with SHA-256 {found}, not the pinned {bytes} bytes with {sha256}",
                answer.body.len()
            ));
        }
    }
    Ok(TABLES.join(", "))
}

fn chesscom_games(fetch: &mut Fetch) -> Found {
    let player = format!(
        "{}/pub/player/{CHESSCOM_PLAYER}/games/",
        sources::CHESSCOM.url
    );
    let url = format!("{player}archives");
    let answer: serde_json::Value = serde_json::from_slice(&fetch(&Request::get(&url))?.body)
        .map_err(|_| format!("{url} answered with no JSON"))?;
    let archives = answer["archives"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let months = archives
        .iter()
        .filter(|archive| archive.as_str().is_some_and(|a| a.starts_with(&player)))
        .count();
    if months > 0 && months == archives.len() {
        Ok(format!("{months} months of {CHESSCOM_PLAYER}'s games"))
    } else {
        Err(format!("{url} answered with no months of games"))
    }
}

fn check_all(fetch: &mut Fetch, known: &Known) -> Vec<(Source, Found)> {
    sources::DOWNLOADS
        .iter()
        .map(|source| {
            let found = match check_of(source) {
                Some(check) => check(fetch, known),
                None => Err("no check is written for it (source_check.rs `check_of`)".into()),
            };
            (*source, found)
        })
        .collect()
}

fn report(results: &[(Source, Found)]) -> Result {
    let failed: Vec<String> = results
        .iter()
        .filter_map(|(source, found)| {
            found.as_ref().err().map(|why| {
                format!(
                    "{} ({}), run by {}: {why}.",
                    source.name, source.url, source.owner
                )
            })
        })
        .collect();
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} of {} download sources no longer serve what KChess reads:\n{}",
            failed.len(),
            results.len(),
            failed.join("\n")
        ))
    }
}

fn curl_args(request: &Request, headers: &str, body: &str, token: bool) -> Vec<String> {
    let mut args: Vec<String> = [
        "--silent",
        "--show-error",
        "--fail",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
    ]
    .iter()
    .map(|arg| arg.to_string())
    .collect();
    args.extend([
        "--max-time".into(),
        MAX_SECONDS.to_string(),
        "--connect-timeout".into(),
        CONNECT_SECONDS.to_string(),
        "--max-filesize".into(),
        MAX_ANSWER.to_string(),
        "--user-agent".into(),
        USER_AGENT.into(),
        "--dump-header".into(),
        headers.into(),
        "--output".into(),
        body.into(),
    ]);
    if let Some(bytes) = request.range {
        args.extend(["--range".into(), format!("0-{}", bytes - 1)]);
    }
    if let Some(accept) = request.accept {
        args.extend(["--header".into(), format!("Accept: {accept}")]);
    }
    if token {
        args.extend(["--config".into(), "-".into()]);
    }
    args.push(request.url.clone());
    args
}

fn last_answer(headers: &str) -> (Option<u16>, Option<u64>) {
    let last = headers
        .rmatch_indices("HTTP/")
        .find(|(at, _)| *at == 0 || headers[..*at].ends_with('\n'))
        .map_or(headers, |(at, _)| &headers[at..]);
    let status = last
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse().ok());
    let total = last.lines().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.trim()
            .eq_ignore_ascii_case("content-range")
            .then(|| value.trim().rsplit('/').next()?.parse().ok())?
    });
    (status, total)
}

fn github_token() -> Option<String> {
    ["GH_TOKEN", "GITHUB_TOKEN"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|token| !token.is_empty()))
}

fn curl(request: &Request) -> Result<Answer> {
    let dir = tempfile::tempdir().map_err(|cause| cause.to_string())?;
    let (headers, body) = (dir.path().join("headers"), dir.path().join("body"));
    let token = github_token().filter(|_| request.url.starts_with("https://api.github.com/"));
    let args = curl_args(
        request,
        &headers.to_string_lossy(),
        &body.to_string_lossy(),
        token.is_some(),
    );
    let mut child = Command::new("curl")
        .args(&args)
        .stdin(if token.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|cause| format!("Cannot run curl: {cause}"))?;
    if let (Some(token), Some(mut stdin)) = (token, child.stdin.take()) {
        writeln!(stdin, "header = \"Authorization: Bearer {token}\"")
            .map_err(|cause| format!("Cannot hand curl the GitHub token: {cause}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|cause| cause.to_string())?;
    if !out.status.success() {
        return Err(format!(
            "{} could not be read: {}",
            request.url,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let headers = std::fs::read_to_string(&headers).unwrap_or_default();
    let (status, total) = last_answer(&headers);
    if request.range.is_some() && status != Some(206) {
        return Err(format!(
            "{} answered {} to a request for its first bytes, not 206",
            request.url,
            status.map_or("nothing".into(), |s| s.to_string())
        ));
    }
    let body = std::fs::read(&body).map_err(|cause| cause.to_string())?;
    Ok(Answer { body, total })
}

pub fn run(_args: &[String]) -> Result {
    let (year, month, _) = civil_date(unix_now());
    let known = Known {
        today: (year, month),
        tables: kchess_upstream::tablebases::FILES,
    };
    let results = check_all(&mut curl, &known);
    for (source, found) in &results {
        match found {
            Ok(evidence) => say(&format!("ok      {}: {evidence}", source.name)),
            Err(why) => say(&format!("FAILED  {}: {why}", source.name)),
        }
    }
    report(&results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_download_has_a_check_and_every_source_is_listed() {
        for source in sources::DOWNLOADS {
            assert!(check_of(source).is_some(), "{} has no check", source.name);
        }
        for source in sources::SERVICES {
            assert!(
                check_of(source).is_none(),
                "{} is checked but listed as a service",
                source.name
            );
        }
        let text = include_str!("../../../crates/kchess-upstream/src/sources.rs");
        let declared = text.matches(": Source = Source {").count();
        assert_eq!(
            declared,
            sources::EVERY_SOURCE
                .iter()
                .map(|list| list.len())
                .sum::<usize>(),
            "each Source in sources.rs is in DOWNLOADS, SERVICES or OTHER_ADDRESSES"
        );
    }

    fn addresses_outside_sources(files: &[(String, String)]) -> Vec<String> {
        let local = [
            "http://127.0.0.1",
            "http://localhost",
            "http://{",
            "http://[",
        ];
        let mut found = Vec::new();
        for (path, text) in files {
            if crate::boundaries::is_test_file(path) {
                continue;
            }
            for (index, line) in crate::boundaries::shipped(text).lines().enumerate() {
                for (at, _) in line.match_indices("\"http") {
                    let literal = &line[at + 1..];
                    let rest = literal
                        .strip_prefix("https://")
                        .or_else(|| literal.strip_prefix("http://"));
                    let named = rest.is_some_and(|rest| !rest.starts_with('"'));
                    if named && !local.iter().any(|local| literal.starts_with(local)) {
                        found.push(format!("{path}:{}", index + 1));
                    }
                }
            }
        }
        found
    }

    const CORE_SOURCES: [&str; 8] = [
        "crates/kchess-core-base/src",
        "crates/kchess-core-store/src",
        "crates/kchess-core-lichess/src",
        "crates/kchess-core-chesscom/src",
        "crates/kchess-core-voice/src",
        "crates/kchess-core-gamedb/src",
        "crates/kchess-core-engine/src",
        "crates/kchess-core/src",
    ];

    #[test]
    fn every_third_party_address_is_a_source() {
        let mut files = Vec::new();
        for core in CORE_SOURCES {
            crate::util::sources_under(&crate::util::root(), core, &mut files).unwrap();
        }
        assert!(files.len() > 50);
        let found = addresses_outside_sources(&files);
        assert!(
            found.is_empty(),
            "Third-party addresses belong in crates/kchess-upstream/src/sources.rs, with their owner \
             (and a source-check for a download):\n{}",
            found.join("\n")
        );
    }

    #[test]
    fn the_address_scan_reads_a_windows_checkout_alike() {
        let mut files = Vec::new();
        for core in CORE_SOURCES {
            crate::util::sources_under(&crate::util::root(), core, &mut files).unwrap();
        }
        let lf = addresses_outside_sources(&files);
        let crlf: Vec<(String, String)> = files
            .iter()
            .map(|(path, text)| {
                (
                    path.clone(),
                    text.replace("\r\n", "\n").replace('\n', "\r\n"),
                )
            })
            .collect();
        assert_eq!(addresses_outside_sources(&crlf), lf);
    }

    #[test]
    fn curl_has_a_deadline_https_only_and_the_token_off_the_command_line() {
        let request = Request {
            range: Some(4),
            accept: Some("application/x-chess-pgn"),
            ..Request::get("https://example.org/a")
        };
        let args = curl_args(&request, "h", "b", true);
        let after = |flag: &str| args[args.iter().position(|arg| arg == flag).unwrap() + 1].clone();
        assert_eq!(after("--max-time"), "60");
        assert_eq!(after("--connect-timeout"), "20");
        assert_eq!(after("--proto"), "=https");
        assert_eq!(after("--proto-redir"), "=https");
        assert_eq!(after("--range"), "0-3");
        assert_eq!(after("--config"), "-");
        assert!(args.contains(&"--fail".to_string()));
        assert_eq!(args.last().unwrap(), "https://example.org/a");
        assert!(!args.join(" ").contains("Bearer"));
        assert!(
            !curl_args(&Request::get("https://x.org"), "h", "b", false)
                .contains(&"--config".to_string())
        );
    }
}
