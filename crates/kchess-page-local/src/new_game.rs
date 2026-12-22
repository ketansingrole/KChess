use super::*;
use crate::game::new_game::{self, Choices, number960};
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;

type StartGame = Box<dyn Fn(Setup, Option<LocalClock>, &mut Window, &mut App)>;

pub(super) struct NewGame {
    variant: Choices,
    number: Entity<InputState>,
    fen: Entity<InputState>,
    clock: Choices,
    odds: Entity<InputState>,
    on_start: StartGame,
    _subscriptions: Vec<Subscription>,
}

impl NewGame {
    pub(super) fn new(
        current: &Setup,
        on_start: impl Fn(Setup, Option<LocalClock>, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> NewGame {
        let current_variant = current.variant;
        let row = Variant::ALL
            .iter()
            .position(|variant| *variant == current_variant)
            .unwrap_or(0);
        let variant = new_game::variant_select(|| Variant::ALL.iter().copied(), row, window, cx);
        let current_number = chess960_number(current);
        let number = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            let n = current_number
                .or_else(|| crate::game::drawn(kchess_games::random_chess960()))
                .unwrap_or(518);
            input.set_value(n.to_string(), window, cx);
            input
        });
        let typed_fen = own_start(current);
        let fen = cx.new(|cx| {
            let label = new_game::start_label(current_variant);
            let mut input = InputState::new(window, cx).placeholder(label);
            if let Some(fen) = typed_fen {
                input.set_value(fen, window, cx);
            }
            input
        });
        let clock = new_game::clock_select(0, window, cx);
        let odds = cx.new(|cx| InputState::new(window, cx));
        let refresh = |_: &mut NewGame,
                       _: Entity<InputState>,
                       _: &InputEvent,
                       cx: &mut Context<NewGame>| cx.notify();
        let subscriptions = vec![
            cx.subscribe(&number, refresh),
            cx.subscribe(&fen, refresh),
            cx.subscribe(&odds, refresh),
            cx.subscribe_in(
                &variant,
                window,
                |this, _, _: &SelectEvent<Vec<SharedString>>, window, cx| {
                    let label = new_game::start_label(this.chosen_variant(cx));
                    this.fen
                        .update(cx, |input, cx| input.set_placeholder(label, window, cx));
                    cx.notify()
                },
            ),
            cx.subscribe(&clock, |_, _, _: &SelectEvent<Vec<SharedString>>, cx| {
                cx.notify()
            }),
        ];
        NewGame {
            variant,
            number,
            fen,
            clock,
            odds,
            on_start: Box::new(on_start),
            _subscriptions: subscriptions,
        }
    }

    fn chosen_variant(&self, cx: &App) -> Variant {
        Variant::ALL
            .get(new_game::row(&self.variant, cx))
            .copied()
            .unwrap_or_default()
    }

    fn number960(&self, cx: &App) -> Option<i64> {
        number960(self.number.read(cx).value().as_ref())
    }

    fn fen_problem(&self, cx: &App) -> Option<SharedString> {
        fen_problem(self.chosen_variant(cx), self.fen.read(cx).value().as_ref())
            .map(SharedString::from)
    }

    fn setup(&self, cx: &App) -> Option<Setup> {
        chosen_setup(
            self.chosen_variant(cx),
            self.number.read(cx).value().as_ref(),
            self.fen.read(cx).value().as_ref(),
        )
    }

    fn clock(&self, cx: &App) -> Option<LocalClock> {
        chosen_clock(
            new_game::row(&self.clock, cx),
            self.odds.read(cx).value().as_ref(),
        )
    }
}

fn chess960_number(current: &Setup) -> Option<i64> {
    (current.variant == Variant::Chess960)
        .then(|| new_game::chess960_number(&current.fen))
        .flatten()
}

fn own_start(current: &Setup) -> Option<String> {
    let usual = match current.variant {
        Variant::Chess960 => return None,
        variant => variant.default_fen(),
    };
    (usual != current.fen).then(|| current.fen.clone())
}

fn fen_problem(variant: Variant, fen: &str) -> Option<String> {
    let text = fen.trim();
    if variant == Variant::Chess960 || text.is_empty() {
        return None;
    }
    crate::game::setup_problem(variant, text).map(|problem| kchess_ui::text::said(&problem))
}

fn chosen_setup(variant: Variant, number: &str, fen: &str) -> Option<Setup> {
    if variant == Variant::Chess960 {
        return number960(number).map(|n| Setup {
            variant,
            fen: chess960(n),
        });
    }
    let text = fen.trim();
    if text.is_empty() {
        return Some(Setup::of(variant));
    }
    if fen_problem(variant, text).is_some() {
        return None;
    }
    Some(if variant == Variant::Standard {
        crate::game::setup_from_fen(text)
    } else {
        Setup {
            variant,
            fen: text.to_string(),
        }
    })
}

fn chosen_clock(row: usize, odds: &str) -> Option<LocalClock> {
    let (minutes, increment) = new_game::clock_at(row)?;
    let odds = odds.trim().parse::<f64>().ok().filter(|m| {
        *m >= 1.
            && Clock {
                minutes: *m,
                increment,
            }
            .fits()
    });
    Some(LocalClock {
        white: Clock { minutes, increment },
        black: Clock {
            minutes: odds.unwrap_or(minutes),
            increment,
        },
    })
}

impl NewGame {
    fn render_chess960(&self, cx: &Context<Self>, palette: &Palette) -> Div {
        new_game::chess960_field(
            &self.number,
            self.number960(cx)
                .is_none()
                .then(|| text::local::ENTER_A_NUMBER_FROM_0_TO.into()),
            cx.listener(|this, _, window, cx| {
                if new_game::draw_number(&this.number, window, cx) {
                    cx.notify();
                }
            }),
            palette,
        )
    }

    fn render_clock_fields(&self, no_clock: bool, palette: &Palette) -> Div {
        h_flex()
            .gap(space::M)
            .items_start()
            .child(
                widgets::field(
                    text::local::CLOCK.as_str(),
                    Select::new(&self.clock).accessibility_label(text::local::CLOCK),
                    None,
                    palette,
                )
                .flex_1(),
            )
            .child(
                widgets::field(
                    text::local::BLACKS_MINUTES_ODDS.as_str(),
                    Input::new(&self.odds)
                        .aria_label(text::local::BLACKS_MINUTES_ODDS)
                        .disabled(no_clock),
                    None,
                    palette,
                )
                .child(
                    div()
                        .text_size(font::BODY)
                        .text_color(palette.text_muted)
                        .child(text::local::LEAVE_EMPTY_FOR_EQUAL_TIME),
                )
                .flex_1(),
            )
    }
}

impl Render for NewGame {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let variant = self.chosen_variant(cx);
        let hint = Some(text::variant_hint(variant).as_str().to_string());
        let setup = self.setup(cx);
        let no_clock = self
            .clock
            .read(cx)
            .selected_index(cx)
            .is_none_or(|index| index.row == 0);
        v_flex()
            .gap(space::L)
            .child(new_game::variant_field(&self.variant, hint, &palette))
            .when(variant == Variant::Chess960, |form| {
                form.child(self.render_chess960(cx, &palette))
            })
            .when(variant != Variant::Chess960, |form| {
                form.child(new_game::start_fen_field(
                    &self.fen,
                    self.fen_problem(cx),
                    &palette,
                ))
            })
            .child(self.render_clock_fields(no_clock, &palette))
            .child(new_game::actions(
                "cancel-local",
                ("start-local", text::local::START.as_str()),
                setup.is_none(),
                cx.listener(|this, _, window, cx| {
                    let Some(setup) = this.setup(cx) else {
                        return;
                    };
                    let clock = this.clock(cx);
                    window.close_dialog(cx);
                    (this.on_start)(setup, clock, window, cx);
                }),
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::chess960_number;
    use super::own_start;
    use super::{Setup, Variant, chess960, chosen_clock, chosen_setup, fen_problem};
    use kchess_domain::games::Clock;
    use kchess_domain::games::local::LocalClock;

    use kchess_domain::games::local::LocalGame;

    #[test]
    fn a_standard_fen_castling_from_chess960_squares_plays_as_chess960() {
        let fen = chess960(0);
        let setup = chosen_setup(Variant::Standard, "", &fen);
        assert_eq!(setup.map(|setup| setup.variant), Some(Variant::Chess960));
    }

    #[test]
    fn a_position_the_variants_rules_refuse_cannot_start() {
        let start_with_pawns = Variant::Standard.default_fen();
        assert!(fen_problem(Variant::RacingKings, &start_with_pawns).is_some());
        assert_eq!(
            chosen_setup(Variant::RacingKings, "", &start_with_pawns),
            None
        );
        assert!(fen_problem(Variant::Crazyhouse, "not-a-fen").is_some());
    }

    #[test]
    fn odds_no_game_could_start_with_give_equal_time() {
        for even in ["181", "1e306", "inf", "infinity", "NaN"] {
            let clock = chosen_clock(4, even);
            assert_eq!(
                clock.map(|clock| clock.black.minutes),
                Some(10.),
                "{even:?}"
            );
        }
        assert_eq!(
            chosen_clock(4, "180").map(|clock| clock.black.minutes),
            Some(180.)
        );
    }

    #[test]
    fn every_clock_the_form_chooses_starts_a_game() {
        for row in 0..crate::game::CLOCKS.len() {
            for odds in ["", "1", "180", "181", "inf", "NaN", "-1"] {
                let mut game = match LocalGame::resume(None, 0.) {
                    Ok(game) => game,
                    Err(cause) => panic!("a new game: {cause}"),
                };
                let clock = chosen_clock(row, odds);
                assert_eq!(
                    game.start(Setup::standard(), clock, 0.),
                    Ok(()),
                    "row {row}, odds {odds:?}"
                );
            }
        }
    }

    const ENDGAME: &str = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1";

    #[test]
    fn a_chess960_game_is_chosen_by_its_number_whatever_the_fen() {
        let setup = chosen_setup(Variant::Chess960, "518", "not-a-fen");
        assert_eq!(
            setup,
            Some(Setup {
                variant: Variant::Chess960,
                fen: chess960(518),
            })
        );
        assert_eq!(fen_problem(Variant::Chess960, "not-a-fen"), None);
    }

    #[test]
    fn a_chess960_game_without_a_number_cannot_start() {
        assert_eq!(chosen_setup(Variant::Chess960, "1000", ""), None);
    }

    #[test]
    fn an_empty_fen_starts_the_variants_usual_position() {
        for variant in Variant::ALL
            .iter()
            .copied()
            .filter(|variant| *variant != Variant::Chess960)
        {
            assert_eq!(chosen_setup(variant, "", "  "), Some(Setup::of(variant)));
            assert_eq!(fen_problem(variant, "  "), None);
        }
    }

    #[test]
    fn a_typed_fen_is_trimmed_and_kept_in_its_variant() {
        let typed = format!(" {ENDGAME} ");
        assert_eq!(
            chosen_setup(Variant::KingOfTheHill, "", &typed),
            Some(Setup {
                variant: Variant::KingOfTheHill,
                fen: ENDGAME.to_string(),
            })
        );
        assert_eq!(
            chosen_setup(Variant::Standard, "", &typed),
            Some(Setup {
                variant: Variant::Standard,
                fen: ENDGAME.to_string(),
            })
        );
    }

    #[test]
    fn the_form_opens_on_a_chess960_games_number() {
        let current = Setup {
            variant: Variant::Chess960,
            fen: chess960(42),
        };
        assert_eq!(chess960_number(&current), Some(42));
        assert_eq!(own_start(&current), None);
        assert_eq!(chess960_number(&Setup::standard()), None);
    }

    #[test]
    fn the_form_opens_on_the_position_a_game_started_from_unless_it_is_the_usual_one() {
        assert_eq!(own_start(&Setup::standard()), None);
        assert_eq!(own_start(&Setup::of(Variant::Horde)), None);
        let endgame = Setup {
            variant: Variant::Standard,
            fen: ENDGAME.to_string(),
        };
        assert_eq!(own_start(&endgame).as_deref(), Some(ENDGAME));
    }

    #[test]
    fn no_clock_is_an_untimed_game() {
        assert_eq!(chosen_clock(0, "3"), None);
        assert_eq!(chosen_clock(crate::game::CLOCKS.len(), ""), None);
    }

    #[test]
    fn a_clock_gives_both_sides_the_same_time_without_odds() {
        let clock = chosen_clock(1, "");
        let three_two = Clock {
            minutes: 3.,
            increment: 2.,
        };
        assert_eq!(
            clock,
            Some(LocalClock {
                white: three_two,
                black: three_two,
            })
        );
    }

    #[test]
    fn blacks_minutes_give_odds_from_one_minute() {
        let black = |odds: &str| chosen_clock(4, odds).map(|clock| clock.black);
        assert_eq!(
            black(" 1 "),
            Some(Clock {
                minutes: 1.,
                increment: 0.,
            })
        );
        for even in ["0.5", "0", "-3", "five"] {
            assert_eq!(
                black(even).map(|clock| clock.minutes),
                Some(10.),
                "{even:?}"
            );
        }
    }
}
