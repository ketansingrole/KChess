use std::path::Path;

use crate::source_check::sources::{self, EVERY_SOURCE, Source};
use crate::util::{self, Result, escape_markup};

const HELP_HOSTS: &str = "apps/gpui/help/privacy-hosts.md";
const SITE_POLICY: &str = "site/privacy.html";
const SITE_START: &str = "<!-- hosts -->";
const SITE_END: &str = "<!-- /hosts -->";

fn every_source() -> impl Iterator<Item = &'static Source> {
    EVERY_SOURCE.iter().flat_map(|list| list.iter())
}

fn runner(source: &Source) -> &'static str {
    source
        .owner
        .split_once(" (")
        .map_or(source.owner, |(runner, _)| runner)
}

pub fn markdown() -> String {
    let mut text = String::from(
        "## Where KChess connects\n\n\
         KChess connects to these addresses only when you use what needs them. Each one sees your \
         IP address, as with any connection.\n\n",
    );
    for source in every_source() {
        text.push_str(&format!(
            "- **{}**, {}, run by {}: {}\n",
            sources::host_of(source.url),
            source.name,
            runner(source),
            source.sends
        ));
    }
    text
}

pub fn html() -> String {
    let mut text = String::from("<ul>\n");
    for source in every_source() {
        text.push_str(&format!(
            "        <li><strong>{}</strong>, {}, run by {}: {}</li>\n",
            sources::host_of(source.url),
            escape_markup(source.name),
            escape_markup(runner(source)),
            escape_markup(source.sends)
        ));
    }
    text.push_str("      </ul>");
    text
}

fn with_hosts(page: &str) -> Result<String> {
    let start = page
        .find(SITE_START)
        .ok_or_else(|| format!("{SITE_POLICY} has no {SITE_START} line"))?
        + SITE_START.len();
    let end = page
        .find(SITE_END)
        .ok_or_else(|| format!("{SITE_POLICY} has no {SITE_END} line"))?;
    Ok(format!(
        "{}\n      {}\n      {}",
        &page[..start],
        html(),
        &page[end..]
    ))
}

fn read(root: &Path, path: &str) -> Result<String> {
    std::fs::read_to_string(root.join(path))
        .map(|text| text.replace("\r\n", "\n"))
        .map_err(|cause| format!("Could not read {path}: {cause}"))
}

pub fn write() -> Result {
    let root = util::root();
    let site = with_hosts(&read(&root, SITE_POLICY)?)?;
    for (path, text) in [(HELP_HOSTS, markdown()), (SITE_POLICY, site)] {
        std::fs::write(root.join(path), text)
            .map_err(|cause| format!("Could not write {path}: {cause}"))?;
    }
    util::say("Wrote the privacy policy's addresses");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hosts_in_sources() -> Vec<String> {
        let text = include_str!("../../../crates/kchess-upstream/src/sources.rs");
        let mut hosts: Vec<String> = text
            .match_indices("\"https://")
            .filter_map(|(at, _)| text[at + 1..].split('"').next())
            .map(|address| sources::host_of(address).to_string())
            .filter(|host| !host.is_empty())
            .collect();
        hosts.sort();
        hosts.dedup();
        hosts
    }

    #[test]
    fn the_policy_holds_what_the_sources_make() {
        let root = util::root();
        let stale = "run `cargo xtask privacy-policy` and commit what it writes";
        assert_eq!(
            read(&root, HELP_HOSTS).unwrap(),
            markdown(),
            "{HELP_HOSTS} is not what the core's sources make: {stale}"
        );
        let site = read(&root, SITE_POLICY).unwrap();
        assert_eq!(
            site,
            with_hosts(&site).unwrap(),
            "{SITE_POLICY} is not what the core's sources make: {stale}"
        );
    }

    #[test]
    fn every_address_the_core_reaches_is_in_the_policy() {
        let root = util::root();
        let help = read(&root, HELP_HOSTS).unwrap();
        let site = read(&root, SITE_POLICY).unwrap();
        let hosts = hosts_in_sources();
        for expected in [
            "lichess.org",
            "api.chess.com",
            "api.github.com",
            "github.com",
            "image.lichess.org",
            "api.openai.com",
        ] {
            assert!(hosts.iter().any(|host| host == expected), "{expected}");
        }
        for host in hosts {
            let named = format!("<strong>{host}</strong>");
            assert!(site.contains(&named), "{SITE_POLICY} leaves out {host}");
            let named = format!("**{host}**");
            assert!(help.contains(&named), "{HELP_HOSTS} leaves out {host}");
        }
    }

    #[test]
    fn the_runner_is_the_owner_before_its_details() {
        assert_eq!(runner(&sources::CHESSCOM), "Chess.com");
        assert_eq!(runner(&sources::LICHESS), "Lichess");
        assert_eq!(
            sources::host_of("https://api.github.com/repos/x"),
            "api.github.com"
        );
    }
}
