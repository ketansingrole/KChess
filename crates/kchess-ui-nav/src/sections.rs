use gpui_kit::component::Icon;
use kchess_ui::icon;
use kchess_ui::text;

pub use kchess_contracts::types::SettingsSection as Section;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SectionGroup {
    Interface,
    Play,
    Analysis,
    Lichess,
    System,
}

impl SectionGroup {
    pub const ALL: [SectionGroup; 5] = [
        SectionGroup::Interface,
        SectionGroup::Play,
        SectionGroup::Analysis,
        SectionGroup::Lichess,
        SectionGroup::System,
    ];

    pub fn heading(self) -> &'static str {
        match self {
            SectionGroup::Interface => text::nav::INTERFACE.as_str(),
            SectionGroup::Play => text::NAV_PLAY.as_str(),
            SectionGroup::Analysis => text::nav::ANALYSIS.as_str(),
            SectionGroup::Lichess => text::NAV_LICHESS.as_str(),
            SectionGroup::System => text::nav::SYSTEM.as_str(),
        }
    }

    pub fn sections(self) -> impl Iterator<Item = Section> {
        Section::ALL
            .iter()
            .copied()
            .filter(move |section| section.group() == self)
    }
}

pub trait SectionExt {
    fn label(self) -> &'static str;
    fn icon(self) -> Icon;
    fn group(self) -> SectionGroup;
}

impl SectionExt for Section {
    fn label(self) -> &'static str {
        match self {
            Section::Appearance => text::nav::APPEARANCE,
            Section::Themes => text::nav::THEMES,
            Section::Sound => text::nav::SOUND,
            Section::Notifications => text::nav::NOTIFICATIONS,
            Section::Gameplay => text::nav::GAMEPLAY,
            Section::Gestures => text::nav::GESTURES,
            Section::Voice => text::nav::VOICE_INPUT,
            Section::Engine => text::nav::CHESS_ENGINE,
            Section::Analysis => text::nav::CLOUD_EVALUATION,
            Section::Ai => text::nav::AI,
            Section::Accounts => text::nav::ACCOUNTS,
            Section::Online => text::nav::ONLINE_PLAY,
            Section::Storage => text::nav::STORAGE,
            Section::Updates => text::nav::UPDATES,
        }
        .as_str()
    }

    fn icon(self) -> Icon {
        icon(describe(self).0)
    }

    fn group(self) -> SectionGroup {
        describe(self).1
    }
}

fn describe(section: Section) -> (&'static str, SectionGroup) {
    use SectionGroup as G;
    match section {
        Section::Appearance => ("palette", G::Interface),
        Section::Themes => ("swatch-book", G::Interface),
        Section::Sound => ("volume-2", G::Interface),
        Section::Notifications => ("bell", G::Interface),
        Section::Gameplay => ("chess-knight", G::Play),
        Section::Gestures => ("hand", G::Play),
        Section::Voice => ("mic", G::Play),
        Section::Engine => ("cpu", G::Analysis),
        Section::Analysis => ("cloud", G::Analysis),
        Section::Ai => ("lightbulb", G::Analysis),
        Section::Accounts => ("user", G::Lichess),
        Section::Online => ("globe", G::Lichess),
        Section::Storage => ("hard-drive", G::System),
        Section::Updates => ("refresh-cw", G::System),
    }
}

#[cfg(test)]
mod tests {
    use super::Section;
    use super::SectionExt as _;
    use super::SectionGroup;

    #[test]
    fn each_category_is_listed_once_under_its_group() {
        let listed: Vec<Section> = SectionGroup::ALL
            .into_iter()
            .flat_map(SectionGroup::sections)
            .collect();
        assert_eq!(listed, Section::ALL);
        let headings: Vec<_> = SectionGroup::ALL.map(SectionGroup::heading).into();
        assert_eq!(
            headings,
            ["Interface", "Play", "Analysis", "Lichess", "System"]
        );
        assert_eq!(Section::Voice.label().to_string(), "Voice input");
        assert_eq!(Section::Accounts.group(), SectionGroup::Lichess);
    }
}
