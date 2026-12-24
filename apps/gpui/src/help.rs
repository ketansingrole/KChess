use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::text::TextView;
use gpui_kit::component::{Selectable as _, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::*;
use kchess_ui::direction::LogicalEdges as _;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::theme::font;

use crate::assets::icon;
use crate::pages::Page;
use crate::theme::Palette;
use crate::theme::font::TextRole as _;

pub(crate) use actions::*;

#[expect(
    clippy::disallowed_types,
    reason = "GPUI builds an action from its JSON in a keymap (Action::build)"
)]
mod actions {
    gpui_kit::actions!(kchess, [ShowHelp]);
}

pub(crate) struct Article {
    pub(crate) key: &'static str,
    pub(crate) pages: &'static [Page],
    pub(crate) icon: &'static str,
    pub(crate) keywords: &'static str,
    pub(crate) text: &'static str,
}

impl Article {
    pub(crate) fn title(&self) -> &'static str {
        self.text
            .lines()
            .next()
            .and_then(|line| line.strip_prefix("# "))
            .unwrap_or(self.key)
    }

    fn topic(&self) -> &'static str {
        use kchess_ui::text;
        match self.pages {
            [Page::Puzzles] => text::PAGE_PUZZLES.as_str(),
            [Page::Tournaments] => text::PAGE_TOURNAMENTS.as_str(),
            [Page::Openings, Page::Books] => text::app::OPENINGS_AND_BOOKS.as_str(),
            [Page::Friends, Page::Players, Page::Teams] => text::app::PLAYERS_AND_TEAMS.as_str(),
            [Page::Local] => text::PAGE_LOCAL.as_str(),
            [Page::Computer] => text::PAGE_COMPUTER.as_str(),
            [Page::Analysis] => text::PAGE_ANALYSIS.as_str(),
            [Page::Editor] => text::PAGE_EDITOR.as_str(),
            _ => self.title(),
        }
    }

    fn body(&self) -> &'static str {
        self.text
            .split_once('\n')
            .map_or("", |(_, body)| body.trim_start())
    }

    pub(crate) fn words(&self) -> String {
        format!("{} {}", self.keywords, self.body())
    }
}

pub(crate) const ARTICLES: &[Article] = &[
    Article {
        key: "getting-started",
        pages: &[Page::Dashboard],
        icon: "house",
        keywords: "start new first account offline what works",
        text: include_str!("../help/getting-started.md"),
    },
    Article {
        key: "play-the-computer",
        pages: &[Page::Computer],
        icon: "cpu",
        keywords: "stockfish engine bot level strength",
        text: include_str!("../help/play-the-computer.md"),
    },
    Article {
        key: "play-on-lichess",
        pages: &[Page::Online],
        icon: "globe",
        keywords: "online opponent rated casual correspondence challenge",
        text: include_str!("../help/play-on-lichess.md"),
    },
    Article {
        key: "analyse-a-game",
        pages: &[Page::Analysis],
        icon: "microscope",
        keywords: "analysis review engine accuracy blunder centipawn acpl explorer",
        text: include_str!("../help/analyse-a-game.md"),
    },
    Article {
        key: "your-games",
        pages: &[Page::History],
        icon: "history",
        keywords: "history past games sync review",
        text: include_str!("../help/your-games.md"),
    },
    Article {
        key: "puzzles",
        pages: &[Page::Puzzles],
        icon: "puzzle",
        keywords: "storm streak rush survival tactics offline download",
        text: include_str!("../help/puzzles.md"),
    },
    Article {
        key: "practice",
        pages: &[Page::Practice],
        icon: "graduation-cap",
        keywords: "drills coordinates endgames openings repertoire mistakes",
        text: include_str!("../help/practice.md"),
    },
    Article {
        key: "databases",
        pages: &[Page::Database],
        icon: "database",
        keywords: "pgn import download chess.com search",
        text: include_str!("../help/databases.md"),
    },
    Article {
        key: "studies",
        pages: &[Page::Studies],
        icon: "book-open",
        keywords: "chapters notes arrows repertoire",
        text: include_str!("../help/studies.md"),
    },
    Article {
        key: "tournaments",
        pages: &[Page::Tournaments],
        icon: "trophy",
        keywords: "arena swiss berserk trf team",
        text: include_str!("../help/tournaments.md"),
    },
    Article {
        key: "over-the-board",
        pages: &[Page::Local],
        icon: "users",
        keywords: "two players local friend clock real board",
        text: include_str!("../help/over-the-board.md"),
    },
    Article {
        key: "openings-and-books",
        pages: &[Page::Openings, Page::Books],
        icon: "book-marked",
        keywords: "opening explorer eco train line book pdf diagram",
        text: include_str!("../help/openings-and-books.md"),
    },
    Article {
        key: "board-editor",
        pages: &[Page::Editor],
        icon: "pencil",
        keywords: "editor set up position fen castling",
        text: include_str!("../help/board-editor.md"),
    },
    Article {
        key: "watch",
        pages: &[Page::Watch],
        icon: "tv",
        keywords: "tv broadcast streamers live spectate",
        text: include_str!("../help/watch.md"),
    },
    Article {
        key: "insights",
        pages: &[Page::Insights],
        icon: "chart-pie",
        keywords: "statistics stats openings endgames time accuracy acpl",
        text: include_str!("../help/insights.md"),
    },
    Article {
        key: "following-players-and-teams",
        pages: &[Page::Friends, Page::Players, Page::Teams],
        icon: "user-plus",
        keywords: "friends follow player lookup fide chess.com team",
        text: include_str!("../help/following-players-and-teams.md"),
    },
    Article {
        key: "voice-input",
        pages: &[],
        icon: "mic",
        keywords: "speech speak microphone push to talk",
        text: include_str!("../help/voice-input.md"),
    },
    Article {
        key: "settings",
        pages: &[Page::Settings],
        icon: "settings-2",
        keywords: "preferences options appearance theme engine storage",
        text: include_str!("../help/settings.md"),
    },
    Article {
        key: "keyboard",
        pages: &[],
        icon: "keyboard",
        keywords: "shortcuts keys hotkeys",
        text: include_str!("../help/keyboard.md"),
    },
    Article {
        key: "accounts-and-privacy",
        pages: &[],
        icon: "shield",
        keywords: "lichess chess.com sign in login data privacy keychain",
        text: include_str!("../help/accounts-and-privacy.md"),
    },
    Article {
        key: "privacy",
        pages: &[],
        icon: "eye-off",
        keywords: "privacy data sent hosts addresses delete keychain permissions openai chatgpt",
        text: concat!(
            include_str!("../help/privacy.md"),
            include_str!("../help/privacy-hosts.md")
        ),
    },
    Article {
        key: "report-a-problem",
        pages: &[],
        icon: "file-text",
        keywords: "bug issue crash log diagnostics support",
        text: include_str!("../help/report-a-problem.md"),
    },
];

pub(crate) fn init(cx: &mut App) {
    crate::report::init(cx);
    cx.on_action(|_: &ShowHelp, cx| {
        cx.defer(|cx| {
            if let Some(window) = cx.active_window() {
                window
                    .update(cx, |_, window, cx| {
                        let shown = crate::shell::current_page(cx)
                            .and_then(article_for)
                            .map(|article| article.key);
                        kchess_ui_app::main_window::in_main(window, cx, move |window, cx| {
                            open(shown, window, cx)
                        })
                    })
                    .ok();
            }
        })
    });
}

pub(crate) fn article_for(page: Page) -> Option<&'static Article> {
    ARTICLES
        .iter()
        .find(|article| article.pages.contains(&page))
}

pub(crate) fn open(key: Option<&str>, window: &mut Window, cx: &mut App) {
    let shown = key
        .and_then(|key| ARTICLES.iter().position(|article| article.key == key))
        .unwrap_or(0);
    let view = cx.new(|_| HelpView { shown });
    crate::widgets::open_dialog(window, cx, move |dialog, window, _| {
        let viewport = window.viewport_size();
        let width = (viewport.width - px(64.)).clamp(px(360.), px(760.));
        let height = (viewport.height - px(200.)).max(px(240.));
        let footer = h_flex()
            .w_full()
            .gap(space::S)
            .child(
                Button::new("help-report")
                    .outline()
                    .small()
                    .icon(icon("message-circle"))
                    .label(kchess_ui::text::app::REPORT_A_PROBLEM_2)
                    .on_click(|_, window, cx| {
                        window.close_dialog(cx);
                        crate::report::open(window, cx);
                    }),
            )
            .child(div().flex_1())
            .child(
                Button::new("help-close")
                    .primary()
                    .small()
                    .label(kchess_ui::text::app::CLOSE)
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            );
        dialog
            .title(kchess_ui::text::app::KCHESS_HELP)
            .w(width)
            .child(div().h(height).child(view.clone()))
            .footer(footer)
    });
}

struct HelpView {
    shown: usize,
}

impl Render for HelpView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let shown = &ARTICLES[self.shown.min(ARTICLES.len() - 1)];
        let list = v_flex()
            .id("help-articles")
            .role(Role::List)
            .aria_label(kchess_ui::text::app::ARTICLES)
            .flex_none()
            .w(px(200.))
            .h_full()
            .overflow_y_scroll()
            .gap(space::XXS)
            .children(ARTICLES.iter().enumerate().map(|(index, article)| {
                let selected = index == self.shown;
                Button::new(("help-article", index))
                    .ghost()
                    .small()
                    .w_full()
                    .accessibility_label(article.title())
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .gap(space::XS)
                            .child(icon(article.icon).small())
                            .child(
                                div()
                                    .id(("help-topic", index))
                                    .test_support()
                                    .min_w_0()
                                    .truncate()
                                    .child(article.topic()),
                            ),
                    )
                    .selected(selected)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.shown = index;
                        cx.notify();
                    }))
            }));
        let article = v_flex()
            .id("help-article")
            .test_support()
            .aria_label(shown.title())
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .pad_end(space::S)
            .gap(space::S)
            .child(
                div()
                    .id("help-title")
                    .role(Role::Heading)
                    .text_heading()
                    .text_color(palette.highlighted)
                    .child(shown.title()),
            )
            .child(
                div()
                    .text_size(font::LARGE)
                    .line_height(relative(1.5))
                    .text_color(palette.text)
                    .child(TextView::markdown(("help-text", self.shown), shown.body())),
            );
        h_flex()
            .size_full()
            .items_start()
            .gap(space::L)
            .child(list)
            .child(div().w(px(1.)).h_full().bg(palette.border).flex_none())
            .child(article)
    }
}

#[cfg(test)]
mod tests {
    use super::ARTICLES;
    use kchess_ui_nav::page::PageExt as _;

    #[test]
    fn every_article_is_titled_and_says_something() {
        let mut keys = std::collections::HashSet::new();
        for article in ARTICLES {
            assert!(keys.insert(article.key), "{} twice", article.key);
            assert!(
                article.text.starts_with("# "),
                "{} has no title",
                article.key
            );
            assert!(
                article.body().len() > 200,
                "{} says too little",
                article.key
            );
            assert!(
                !article.text.contains("http"),
                "{} sends people to a website",
                article.key
            );
        }
    }

    #[test]
    fn every_page_has_an_article() {
        for page in crate::pages::Page::all() {
            assert!(
                super::article_for(page).is_some(),
                "{page:?} has no article"
            );
        }
    }

    #[test]
    fn the_privacy_policy_names_where_kchess_connects() {
        let privacy = ARTICLES
            .iter()
            .find(|article| article.key == "privacy")
            .expect("the privacy policy");
        assert_eq!(privacy.title(), "Privacy");
        for host in ["**lichess.org**", "**api.chess.com**", "**api.openai.com**"] {
            assert!(privacy.text.contains(host), "{host}");
        }
    }
}
