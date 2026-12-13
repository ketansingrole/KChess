use super::*;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;

fn offer(glyph: &'static str, text: String, buttons: Vec<AnyElement>, palette: &Palette) -> Div {
    h_flex()
        .gap(space::S)
        .flex_wrap()
        .px(space::M)
        .py(space::S)
        .rounded(radii::BOX)
        .border_1()
        .border_color(palette.border)
        .bg(palette.elevated)
        .text_size(font::BODY)
        .child(icon(glyph).size(icon_size::MEDIUM).flex_none())
        .child(div().flex_1().min_w(px(120.)).child(text))
        .children(buttons)
}

impl OnlinePage {
    fn pending_notice(
        &self,
        online: &OnlineState,
        page: WeakEntity<OnlinePage>,
        palette: &Palette,
    ) -> Option<AnyElement> {
        let pending = self.pending()?;
        let moves = online.moves();
        let setup = online.setup();
        let mut shown = moves.clone();
        shown.push(pending.uci.clone());
        let san = view::sans(setup, &shown).pop().unwrap_or_default();
        let (confirm, cancel) = (page.clone(), page);
        Some(
            offer(
                "check",
                text::online::play(&san),
                vec![
                    Button::new("move-confirm")
                        .small()
                        .primary()
                        .label(text::online::CONFIRM)
                        .tooltip(text::online::RETURN)
                        .on_click(move |_, _, cx| {
                            confirm.update(cx, |page, cx| page.confirm_move(cx)).ok();
                        })
                        .into_any_element(),
                    Button::new("move-cancel")
                        .small()
                        .outline()
                        .label(text::CANCEL)
                        .tooltip(text::online::ESC)
                        .on_click(move |_, _, cx| {
                            cancel.update(cx, |page, cx| page.cancel_move(cx)).ok();
                        })
                        .into_any_element(),
                ],
                palette,
            )
            .into_any_element(),
        )
    }

    pub(super) fn notices(
        &self,
        online: &OnlineState,
        model: &Model,
        page: WeakEntity<OnlinePage>,
        palette: &Palette,
    ) -> Vec<AnyElement> {
        let playing = online.phase() == Phase::Playing;
        let opponent = text::said(&model.online_opponent);
        let now = crate::state::now();
        let seconds_until = |at: Option<f64>| at.map(|at| ((at - now) / 1000.).ceil().max(0.));
        let first_move_in = seconds_until(model.first_move_by).filter(|_| playing);
        let claim_in = (playing && model.opponent_gone)
            .then(|| seconds_until(model.claim_at))
            .flatten();
        let mut notices: Vec<AnyElement> = Vec::new();
        notices.extend(self.pending_notice(online, page, palette));
        if let Some(seconds) = first_move_in {
            notices.push(
                offer(
                    "timer",
                    text::online::move_within_s_or_the_game(&seconds),
                    Vec::new(),
                    palette,
                )
                .into_any_element(),
            );
        }
        if playing {
            notices.extend(offer_notices(model, palette));
        }
        if let Some(seconds) = claim_in {
            notices.push(
                offer(
                    "wifi-off",
                    if seconds > 0. {
                        text::online::left_the_game_you_can_claim(&opponent, &seconds)
                    } else {
                        text::online::left_the_game(&opponent)
                    },
                    if seconds > 0. {
                        Vec::new()
                    } else {
                        vec![
                            small(
                                "claim-win",
                                text::online::CLAIM_VICTORY.as_str(),
                                true,
                                OnlineAction::ClaimVictory,
                            ),
                            small(
                                "claim-draw",
                                text::online::CALL_IT_A_DRAW.as_str(),
                                false,
                                OnlineAction::ClaimDraw,
                            ),
                        ]
                    },
                    palette,
                )
                .into_any_element(),
            );
        }
        if !playing {
            notices.extend(rematch_notice(online, palette));
        }
        notices
    }
}

fn small(id: &'static str, label: &'static str, primary: bool, run: OnlineAction) -> AnyElement {
    Button::new(id)
        .small()
        .when(primary, |button| button.primary())
        .when(!primary, |button| button.outline())
        .label(label)
        .on_click(action(run))
        .into_any_element()
}

fn offer_notices(model: &Model, palette: &Palette) -> Vec<AnyElement> {
    let opponent = text::said(&model.online_opponent);
    let mut notices = Vec::new();
    match model.draw_offer {
        Offer::Theirs => notices.push(
            offer(
                "handshake",
                text::online::offers_a_draw(&opponent),
                vec![
                    small(
                        "draw-accept",
                        text::online::ACCEPT.as_str(),
                        true,
                        OnlineAction::AcceptDraw,
                    ),
                    small(
                        "draw-decline",
                        text::online::DECLINE.as_str(),
                        false,
                        OnlineAction::DeclineDraw,
                    ),
                ],
                palette,
            )
            .into_any_element(),
        ),
        Offer::Mine => notices.push(
            offer(
                "handshake",
                text::online::YOU_OFFERED_A_DRAW.into(),
                vec![small(
                    "draw-cancel",
                    text::online::CANCEL_OFFER.as_str(),
                    false,
                    OnlineAction::DeclineDraw,
                )],
                palette,
            )
            .into_any_element(),
        ),
        Offer::None => {}
    }
    match model.takeback_offer {
        Offer::Theirs => notices.push(
            offer(
                "undo-2",
                text::online::asks_to_take_back_a_move(&opponent),
                vec![
                    small(
                        "takeback-accept",
                        text::online::ACCEPT.as_str(),
                        true,
                        OnlineAction::Takeback,
                    ),
                    small(
                        "takeback-decline",
                        text::online::DECLINE.as_str(),
                        false,
                        OnlineAction::DeclineTakeback,
                    ),
                ],
                palette,
            )
            .into_any_element(),
        ),
        Offer::Mine => notices.push(
            offer(
                "undo-2",
                text::online::TAKEBACK_REQUESTED.into(),
                vec![small(
                    "takeback-cancel",
                    text::CANCEL.as_str(),
                    false,
                    OnlineAction::DeclineTakeback,
                )],
                palette,
            )
            .into_any_element(),
        ),
        Offer::None => {}
    }
    notices
}

fn rematch_notice(online: &OnlineState, palette: &Palette) -> Option<AnyElement> {
    let rematch = online.rematch_offer()?;
    let (accept, decline) = (rematch.clone(), rematch.clone());
    Some(
        offer(
            "repeat",
            text::online::wants_a_rematch(&rematch.opponent.name),
            vec![
                Button::new("rematch-accept")
                    .small()
                    .primary()
                    .label(text::online::ACCEPT)
                    .on_click(move |_, _, cx| {
                        let challenge = accept.clone();
                        crate::state::handle(cx)
                            .update(cx, |online, cx| online.accept(&challenge, cx).detach())
                    })
                    .into_any_element(),
                Button::new("rematch-decline")
                    .small()
                    .outline()
                    .label(text::online::DECLINE)
                    .on_click(move |_, _, cx| {
                        let challenge = decline.clone();
                        crate::state::handle(cx).update(cx, |online, cx| {
                            online.decline(&challenge, DeclineReason::Generic, cx)
                        })
                    })
                    .into_any_element(),
            ],
            palette,
        )
        .into_any_element(),
    )
}
