use super::*;
use kchess_contracts::check::RacerId;
use kchess_contracts::types::PuzzleRace;
use kchess_ui::space;
use kchess_ui::text;

pub(crate) struct RaceResults {
    id: String,
    race: Option<PuzzleRace>,
    loading: crate::loading::Loading,
    at_finish: Option<Task<()>>,
}

impl RaceResults {
    pub(crate) fn new(id: String, cx: &mut Context<Self>) -> RaceResults {
        let mut results = RaceResults {
            id,
            race: None,
            loading: crate::loading::Loading::default(),
            at_finish: None,
        };
        results.load(cx);
        results
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let race = cx.global::<AppCore>().request(calls::build(|| {
            Ok(calls::PuzzleRace {
                id: RacerId::new(self.id.clone())?,
            })
        }));
        self.loading.load(
            cx,
            "puzzles",
            |this: &mut Self| &mut this.loading,
            race,
            |this, answer, cx| {
                if let Ok(race) = answer {
                    this.at_finish = until_finish(&race).map(|left| {
                        kchess_ui_app::timer::after(left, cx, |this, cx| this.load(cx))
                    });
                    this.race = Some(race);
                }
            },
        );
        cx.notify();
    }
}

fn racing(race: &PuzzleRace) -> bool {
    race.finishes_at > kchess_host::now_ms()
}

const LICHESS_LAST_SCORES_DELAY_MS: u64 = 1_000;

fn until_finish(race: &PuzzleRace) -> Option<std::time::Duration> {
    let left = race
        .finishes_at
        .checked_sub(kchess_host::now_ms())
        .filter(|left| *left > 0)?;
    Some(std::time::Duration::from_millis(
        u64::try_from(left)
            .unwrap_or(u64::MAX)
            .saturating_add(LICHESS_LAST_SCORES_DELAY_MS),
    ))
}

impl Render for RaceResults {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let body = v_flex().id("puzzle-race").test_support().gap(space::S);
        if let Some(error) = self.loading.error() {
            return body.child(widgets::retry_line(
                "puzzle-race-retry",
                error.clone(),
                palette.error,
                cx.listener(|this, _, _, cx| this.load(cx)),
            ));
        }
        let Some(race) = &self.race else {
            return body.child(widgets::loading_rows(
                "puzzle-race-loading",
                text::puzzles::LOADING,
                4,
                &palette,
            ));
        };
        let me = crate::accounts::active(cx)
            .unwrap_or_default()
            .to_lowercase();
        let rows: Vec<widgets::Standing> = race
            .players
            .iter()
            .enumerate()
            .map(|(index, player)| widgets::Standing {
                rank: u32::try_from(index + 1).unwrap_or(u32::MAX),
                title: None,
                name: player.name.clone(),
                rating: None,
                detail: None,
                score: player.score.to_string().into(),
                hot: false,
                mine: player.user && player.name.to_lowercase() == me,
                team: false,
            })
            .collect();
        let users: std::collections::HashSet<String> = race
            .players
            .iter()
            .filter(|player| player.user)
            .map(|player| player.name.clone())
            .collect();
        let running = racing(race);
        body.child(
            h_flex()
                .gap(space::S)
                .items_center()
                .child(widgets::hint(
                    if running {
                        text::puzzles::puzzles_racing_now(text::puzzles_count(text::Count::from(
                            race.puzzles,
                        )))
                    } else {
                        text::puzzles_count(text::Count::from(race.puzzles))
                    },
                    &palette,
                ))
                .when(running, |line| {
                    line.child(
                        widgets::text_button("puzzle-race-refresh")
                            .label(text::puzzles::REFRESH)
                            .on_click(cx.listener(|this, _, _, cx| this.load(cx))),
                    )
                }),
        )
        .when(rows.is_empty(), |body| {
            body.child(widgets::hint(text::puzzles::NOBODY_RACED, &palette))
        })
        .children(
            widgets::standings_rows_linked(
                "puzzle-race-player",
                &rows,
                move |row| users.contains(&row.name),
                &palette,
            )
            .zip(&rows)
            .enumerate()
            .map(|(index, (line, row))| {
                div()
                    .id(("puzzle-race-row", index))
                    .test_support()
                    .aria_label(SharedString::from(format!(
                        "{}. {}, {}",
                        row.rank, row.name, row.score
                    )))
                    .child(line)
            }),
        )
    }
}
