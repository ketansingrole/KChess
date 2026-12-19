use crate::util::Result;
use kchess_delta::notes::{Platform, STORE_SUMMARY, Section};

const APP_STORE_CONNECT_MOST_CHARACTERS: usize = 4000;

const PLAIN_LOOK_ALIKES: &[(char, char)] = &[('✕', '×'), ('✖', '×'), ('✗', '×')];

fn app_store_connect_refuses(c: char) -> bool {
    matches!(c as u32,
        0x2600..=0x27BF | 0x2B00..=0x2BFF
        | 0x1F000..=0x1FAFF
        | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF | 0x200D | 0x20E3
        | 0xE000..=0xF8FF | 0xF0000..=0x10FFFF)
}

pub fn plain(notes: &str) -> Result<String> {
    let section = Section {
        version: "",
        date: None,
        lines: notes.lines().collect(),
    };
    let mut blocks: Vec<String> = section.store_summary().into_iter().collect();
    let mut group = None;
    let mut list: Vec<String> = Vec::new();
    let mut items = section.items_on(Platform::Mac);
    items.sort_by_key(|item| item.kind.map(|kind| kind.rank()));
    for item in items {
        if list.is_empty() || item.kind != group {
            if !list.is_empty() {
                blocks.push(list.join("\n"));
                list.clear();
            }
            blocks.extend(item.kind.map(|kind| kind.heading().to_string()));
            group = item.kind;
        }
        list.push(match item.title {
            Some(title) => format!("- {title}: {}", item.text),
            None => format!("- {}", item.text),
        });
    }
    if !list.is_empty() {
        blocks.push(list.join("\n"));
    }
    let text: String = blocks
        .join("\n\n")
        .trim()
        .chars()
        .map(|c| {
            PLAIN_LOOK_ALIKES
                .iter()
                .find(|(symbol, _)| *symbol == c)
                .map_or(c, |(_, plain)| *plain)
        })
        .collect();
    if let Some(c) = text.chars().find(|&c| app_store_connect_refuses(c)) {
        return Err(format!(
            "The release notes have {c:?} (U+{:04X}), which App Store Connect refuses. Write it \
             in words in {}, or give it a plain look-alike in tooling/xtask/src/store_notes.rs.",
            c as u32,
            kchess_delta::notes::FILE
        ));
    }
    let text = if text.is_empty() {
        "Improvements and fixes.".to_string()
    } else {
        text
    };
    Ok(text
        .chars()
        .take(APP_STORE_CONNECT_MOST_CHARACTERS)
        .collect())
}

pub fn summary_for_the_store(section: &Section) -> Result {
    if section.has_store_summary() {
        return Ok(());
    }
    let summary = section.summary().unwrap_or_default();
    let words: Vec<&str> = summary.split(|c: char| !c.is_alphanumeric()).collect();
    let names = |names: &[&str]| words.iter().any(|word| names.contains(word));
    if names(&["Linux", "Windows"]) && !names(&["macOS", "Mac"]) {
        return Err(format!(
            "The {} summary in {} is about Linux or Windows, and the Mac App Store's What's New \
             must describe the Mac app. Add a paragraph that starts with \"{STORE_SUMMARY}\" \
             for the store, then run it again.",
            section.version,
            kchess_delta::notes::FILE
        ));
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result {
    let [input, output] = args else {
        return Err("store-notes needs the notes file and the file to write.".into());
    };
    let notes = std::fs::read_to_string(input).map_err(|cause| format!("{input}: {cause}"))?;
    std::fs::write(output, plain(&notes)?).map_err(|cause| format!("{output}: {cause}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_close_button_symbol_becomes_a_plain_cross() {
        let notes = "- **Settings in a window of its own**: Close it with ✕ or Escape.";
        assert_eq!(
            plain(notes).unwrap(),
            "- Settings in a window of its own: Close it with × or Escape."
        );
    }

    #[test]
    fn githubs_generated_credits_and_footer_stay_off_the_store() {
        let release = "KChess for Linux now runs on more computers.\n\n\
             ### Changed\n\n\
             - The search box now stays at the middle of the window.\n\n\
             ### Fixed\n\n\
             - Leaving Watch now cancels pending checks.\n\n\
             ## What's Changed\n\
             * Add themes by @someone in https://github.com/o/r/pull/1\n\n\
             ## New Contributors\n\
             * @someone made their first contribution in https://github.com/o/r/pull/1\n\n\
             <!-- Release notes generated using configuration in .github/release.yml at v2026.12.1 -->\n\n\n\n\
             **Full Changelog**: https://github.com/o/r/compare/v2026.12.0...v2026.12.1";
        assert_eq!(
            plain(release).unwrap(),
            "KChess for Linux now runs on more computers.\n\n\
             Changed\n\n\
             - The search box now stays at the middle of the window.\n\n\
             Fixed\n\n\
             - Leaving Watch now cancels pending checks."
        );
    }

    #[test]
    fn the_store_hears_only_of_the_mac_app() {
        let release = "KChess for Linux now runs on more computers.\n\n\
             Mac App Store: Delete all data now removes everything and quits.\n\n\
             ### Changed\n\n\
             - The search box now stays at the middle of the window.\n\n\
             ### Fixed\n\n\
             - The AppImage now runs on older Linux versions. *(Linux)*\n\
             - Leaving Watch now cancels pending checks.\n\
             - The installer asks where to install. *(Linux, Windows)*\n\n\
             ### Changed\n\n\
             - The menu bar now names every window. *(macOS)*";
        assert_eq!(
            plain(release).unwrap(),
            "Delete all data now removes everything and quits.\n\n\
             Changed\n\n\
             - The search box now stays at the middle of the window.\n\
             - The menu bar now names every window.\n\n\
             Fixed\n\n\
             - Leaving Watch now cancels pending checks."
        );
    }

    #[test]
    fn notes_with_nothing_for_the_mac_say_improvements_and_fixes() {
        let release = "### Fixed\n\n- The AppImage runs on older Linux versions. *(Linux)*";
        assert_eq!(plain(release).unwrap(), "Improvements and fixes.");
    }

    #[test]
    fn a_summary_only_about_linux_needs_one_for_the_store() {
        fn section(summary: &str) -> Section<'_> {
            Section {
                version: "2026.12.2",
                date: None,
                lines: summary.lines().collect(),
            }
        }
        assert!(
            summary_for_the_store(&section("KChess for Linux now runs on more computers."))
                .is_err()
        );
        for fine in [
            "KChess for Linux now runs on more computers.\n\nMac App Store: Delete all data \
             removes everything.",
            "KChess on Linux and macOS starts faster.",
            "Insights shows the tactics you miss.",
        ] {
            assert_eq!(summary_for_the_store(&section(fine)), Ok(()), "{fine}");
        }
    }

    #[test]
    fn every_section_of_whats_new_goes_to_the_store() {
        let notes =
            std::fs::read_to_string(crate::util::root().join(kchess_delta::notes::FILE)).unwrap();
        for section in notes.split("\n## ").skip(1) {
            let heading = section.lines().next().unwrap_or_default();
            if let Err(error) = plain(section) {
                panic!("## {heading}: {error}");
            }
        }
    }
}
