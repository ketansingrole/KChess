use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::v_flex;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::{EXPLORER_RATINGS, Fen, Username, explorer_rating};
use kchess_contracts::types::{
    LookupOptions, LookupOptionsFields, PositionLookup, PositionLookupKind, RatingSeries,
};
use kchess_contracts::{CoreError, ErrorKind};
use kchess_domain::records::ratings::latest_game_rating;
use kchess_domain::training::repertoire_holes::{Hole, HoleSearch, Place, Reply};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use shakmaty::Color;

use super::check::{
    Step, Target, add_button, add_to_repertoire, answered, line_row, open_line, with_add,
};
use crate::core::AppCore;
use crate::loading::{Epoch, Loading};
use crate::prefs::ViewPreference;
use crate::theme::Palette;
use crate::widgets;
use kchess_ui_board::live_game::Refused;

const RATING_UNKNOWN: u32 = 1600;

pub(crate) fn open(
    steps: Vec<Step>,
    target: Target,
    color: Color,
    window: &mut Window,
    cx: &mut App,
) {
    let view = cx.new(|cx| RatingCheck::new(steps, target, color, cx));
    widgets::open_dialog(window, cx, move |dialog, _, _| {
        dialog
            .title(text::practice::CHECK_AGAINST_PLAYERS_AT_YOUR_RATING.text())
            .w(DialogSize::Large)
            .child(view.clone())
    });
}

fn search(steps: &[Step], color: Color) -> HoleSearch {
    let places = steps
        .iter()
        .map(|step| Place {
            fen: step.fen.clone(),
            theirs: kchess_domain::rules::fen_turn(&step.fen) != color,
            moves: step
                .moves
                .iter()
                .map(|(_, san, after)| (san.clone(), after.clone()))
                .collect(),
        })
        .collect();
    let starts: Vec<usize> = steps
        .iter()
        .enumerate()
        .filter(|(_, step)| step.line.is_empty())
        .map(|(index, _)| index)
        .collect();
    HoleSearch::new(places, &starts)
}

fn percent(share: f64) -> String {
    widgets::format_percent((share * 100.).max(1.))
}

pub(crate) struct RatingCheck {
    list_scroll: widgets::NestedScroll,
    steps: Vec<Step>,
    target: Target,
    color: Color,
    rating: Option<u32>,
    search: HoleSearch,
    looking: Epoch,
    finished: bool,
    failure: Option<CoreError>,
    refused: Refused,
    own_rating: Loading,
    _subscriptions: [Subscription; 2],
}

impl RatingCheck {
    fn new(steps: Vec<Step>, target: Target, color: Color, cx: &mut Context<Self>) -> Self {
        let accounts = kchess_ui_app::accounts::handle(cx);
        let mut this = RatingCheck {
            list_scroll: widgets::NestedScroll::new(),
            search: search(&steps, color),
            steps,
            target,
            color,
            rating: None,
            looking: Epoch::default(),
            finished: false,
            failure: None,
            refused: Refused::default(),
            own_rating: Loading::default(),
            _subscriptions: [
                Refused::watch(cx, |this| &mut this.refused, Self::look_up_next),
                cx.observe(&accounts, |this, accounts, cx| {
                    let signed_out = this
                        .failure
                        .as_ref()
                        .is_some_and(|failure| failure.kind == Some(ErrorKind::Login));
                    if signed_out && !accounts.read(cx).connected().is_empty() {
                        this.look_up_next(cx);
                    }
                    cx.notify();
                }),
            ],
        };
        let account = accounts.read(cx).active(cx);
        match (crate::prefs::get(cx).repertoire_rating, account) {
            (Some(rating), _) => this.start(explorer_rating(i64::from(rating)), cx),
            (None, Some(account)) if !account.is_empty() => this.start_at_own_rating(account, cx),
            (None, _) => this.start(RATING_UNKNOWN, cx),
        }
        this
    }

    fn start_at_own_rating(&mut self, account: String, cx: &mut Context<Self>) {
        let history = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::RatingHistory {
                username: Username::new(account)?,
            })
        }));
        self.own_rating.load(
            cx,
            "repertoire",
            |this| &mut this.own_rating,
            history,
            |this, history: Result<Vec<RatingSeries>, _>, cx| {
                let rating = history
                    .ok()
                    .and_then(|series| latest_game_rating(&series))
                    .map_or(RATING_UNKNOWN, explorer_rating);
                if this.rating.is_none() {
                    this.start(rating, cx);
                }
            },
        );
    }

    fn choose(&mut self, rating: u32, cx: &mut Context<Self>) {
        crate::prefs::set(cx, ViewPreference::RepertoireRating(Some(rating)));
        if self.rating != Some(rating) {
            self.start(rating, cx);
        }
    }

    fn start(&mut self, rating: u32, cx: &mut Context<Self>) {
        self.rating = Some(rating);
        self.search = search(&self.steps, self.color);
        self.finished = false;
        self.look_up_next(cx);
    }

    fn look_up_next(&mut self, cx: &mut Context<Self>) {
        self.failure = None;
        self.refused.asking();
        cx.notify();
        let Some(rating) = self.rating else {
            return;
        };
        let turn = self.looking.start();
        let Some(place) = self.search.asking() else {
            self.finished = true;
            return;
        };
        let fen = self.steps[place].fen.clone();
        let looked_up = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::PositionLookup {
                kind: PositionLookupKind::Opening,
                fen: Fen::new(fen)?,
                options: Some(LookupOptions::new(LookupOptionsFields {
                    ratings: Some(vec![rating]),
                    ..LookupOptionsFields::default()
                })?),
            })
        }));
        let task = cx.spawn(async move |this, cx| {
            let answer = looked_up.await;
            this.update(cx, |this, cx| {
                if this.looking.is_current(turn) {
                    this.looked_up(answer, cx);
                }
            })
            .ok();
        });
        self.looking.hold(task);
    }

    fn looked_up(&mut self, answer: Result<PositionLookup, CoreError>, cx: &mut Context<Self>) {
        self.refused
            .answered(&answer, |this| &mut this.refused, Self::look_up_next, cx);
        match answer {
            Ok(found) => {
                let replies = found.saved.moves.into_iter().map(|played| {
                    let results = [played.white, played.draws, played.black];
                    Reply {
                        uci: played.uci,
                        san: played.san,
                        games: results.into_iter().flatten().sum::<i64>().max(0) as u64,
                    }
                });
                self.search.answered(replies.collect());
                self.look_up_next(cx);
            }
            Err(cause) => {
                kchess_ui_app::loading::failed("repertoire", &cause);
                self.failure = Some(cause);
                cx.notify();
            }
        }
    }

    fn ratings(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .id("repertoire-rating")
            .role(Role::RadioGroup)
            .aria_label(text::practice::PLAYERS_RATING.as_str())
            .flex_wrap()
            .gap(space::XS)
            .children(EXPLORER_RATINGS.map(|rating| {
                widgets::toggle_button(
                    SharedString::from(format!("repertoire-rating-{rating}")),
                    rating.to_string(),
                    self.rating == Some(rating),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.choose(rating, cx)))
            }))
    }

    fn progress(&self, cx: &Context<Self>, palette: &Palette) -> Option<AnyElement> {
        if let Some(failure) = &self.failure {
            if failure.kind == Some(ErrorKind::Login) {
                return Some(
                    h_flex()
                        .gap(space::S)
                        .child(text::said(&failure.said))
                        .child(widgets::connect_lichess("repertoire-rating-connect", cx))
                        .into_any_element(),
                );
            }
            return Some(
                widgets::retry_line(
                    "repertoire-rating-retry",
                    text::said(&failure.said),
                    palette.error,
                    cx.listener(|this, _, _, cx| this.look_up_next(cx)),
                )
                .into_any_element(),
            );
        }
        let rating = self.rating.filter(|_| !self.finished)?;
        Some(
            widgets::loading(
                text::practice::looking_up_what_players_rated(&rating.to_string()),
                palette,
            )
            .into_any_element(),
        )
    }

    fn row(&self, index: usize, hole: &Hole, palette: &Palette) -> AnyElement {
        let step = self.steps[hole.place].clone();
        let uci = hole.reply.uci.clone();
        let reason = [
            text::practice::comes_up_in(&percent(hole.reached)),
            text::practice::share_play_it_here(&percent(hole.share)),
        ]
        .join(" · ");
        let row = line_row(
            ("repertoire-rating-move", index),
            &step,
            &hole.reply.san,
            &reason,
            palette,
        )
        .on_click({
            let (step, uci) = (step.clone(), uci.clone());
            move |_, window, cx| open_line(&step, &uci, window, cx)
        })
        .test_support();
        let target = self.target.clone();
        let add = add_button(("repertoire-rating-add", index), &hole.reply.san)
            .on_click(move |_, window, cx| add_to_repertoire(&target, &step, &uci, window, cx));
        with_add(row, Some(add)).into_any_element()
    }
}

impl Render for RatingCheck {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let holes = self.search.holes();
        let summary = [
            text::practice::positions_looked_up(text::Count::from(self.search.asked())),
            text::practice::moves_without_an_answer(text::Count::from(holes.len())),
        ]
        .join(" · ");
        let rows: Vec<AnyElement> = holes
            .iter()
            .enumerate()
            .map(|(index, hole)| self.row(index, hole, &palette))
            .collect();
        v_flex()
            .gap(space::M)
            .child(self.ratings(cx))
            .children(self.progress(cx, &palette))
            .child(answered(
                ("repertoire-rating-summary", "repertoire-rating-moves"),
                summary,
                rows,
                &self.list_scroll,
                &palette,
            ))
    }
}
