use super::{DatabasePage, MOST_MOVES};
use crate::core::AppCore;
use crate::widgets::Choice;
use gpui_kit::component::input::InputState;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::types::{
    GameDbQuery, GameDbQueryFields, GameDbResult, GameDbSide, GameDbSort, GameDbStructure,
    GameDbTheme, Speed,
};
use kchess_domain::gamedb::manoeuvre::Manoeuvre;
use kchess_domain::gamedb::patterns::{Material, Placement};

pub(super) fn choices(items: &[(&str, kchess_ui::text::Message)]) -> Vec<Choice> {
    items
        .iter()
        .map(|(value, label)| Choice::new(*value, label.text()))
        .collect()
}

pub(super) fn sort_of(key: &str) -> GameDbSort {
    match key {
        "oldest" => GameDbSort::Oldest,
        "rating" => GameDbSort::Rating,
        "interest" => GameDbSort::Interest,
        _ => GameDbSort::Newest,
    }
}

pub(super) fn sort_key(sort: GameDbSort) -> &'static str {
    match sort {
        GameDbSort::Oldest => "oldest",
        GameDbSort::Rating => "rating",
        GameDbSort::Interest => "interest",
        GameDbSort::Newest => "newest",
    }
}

pub(super) fn speed_of(key: &str) -> Option<Speed> {
    Some(match key {
        "ultraBullet" => Speed::UltraBullet,
        "bullet" => Speed::Bullet,
        "blitz" => Speed::Blitz,
        "rapid" => Speed::Rapid,
        "classical" => Speed::Classical,
        "correspondence" => Speed::Correspondence,
        _ => return None,
    })
}

pub(super) fn structure_of(key: &str) -> Option<GameDbStructure> {
    Some(match key {
        "isolatedQueenPawn" => GameDbStructure::IsolatedQueenPawn,
        "hangingPawns" => GameDbStructure::HangingPawns,
        "carlsbad" => GameDbStructure::Carlsbad,
        "maroczyBind" => GameDbStructure::MaroczyBind,
        "stonewall" => GameDbStructure::Stonewall,
        _ => return None,
    })
}

pub(super) fn theme_of(key: &str) -> Option<GameDbTheme> {
    super::THEMES
        .into_iter()
        .find(|theme| theme.as_str() == key)
}

fn moves(text: &str) -> Option<u32> {
    text.trim()
        .parse::<u32>()
        .ok()
        .filter(|moves| *moves <= MOST_MOVES)
}

fn material(text: &str) -> Option<String> {
    Material::parse(text).map(|_| text.trim().to_string())
}

fn pieces(text: &str) -> Option<String> {
    Placement::parse(text).map(|_| text.trim().to_string())
}

fn manoeuvre(text: &str) -> Option<String> {
    Manoeuvre::parse(text).map(|_| text.trim().to_string())
}

fn year(text: &str) -> Option<i32> {
    let text = text.trim();
    (text.len() == 4)
        .then(|| text.parse::<i32>().ok())
        .flatten()
}

pub(super) fn typed(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

fn page_window(page: usize, page_size: usize) -> (u32, u32) {
    (
        u32::try_from(page.saturating_mul(page_size)).unwrap_or(u32::MAX),
        u32::try_from(page_size).unwrap_or(20),
    )
}

#[derive(Default)]
struct TypedFilters {
    player: String,
    event: String,
    from: String,
    to: String,
    min_moves: String,
    max_moves: String,
    material: String,
    pieces: String,
    manoeuvre: String,
    annotator: String,
    comment: String,
}

impl TypedFilters {
    fn applied(&self, side: GameDbSide, query: GameDbQueryFields) -> GameDbQueryFields {
        let player = typed(&self.player);
        GameDbQueryFields {
            side: player.as_ref().map(|_| side),
            player,
            event: typed(&self.event),
            year_from: typed(&self.from).and_then(|text| year(&text)),
            year_to: typed(&self.to).and_then(|text| year(&text)),
            min_moves: typed(&self.min_moves).and_then(|text| moves(&text)),
            max_moves: typed(&self.max_moves).and_then(|text| moves(&text)),
            material: typed(&self.material).and_then(|text| material(&text)),
            pieces: typed(&self.pieces).and_then(|text| pieces(&text)),
            manoeuvre: typed(&self.manoeuvre).and_then(|text| manoeuvre(&text)),
            annotator: typed(&self.annotator),
            comment: typed(&self.comment),
            ..query
        }
    }

    fn any(&self) -> bool {
        [&self.player, &self.event, &self.from, &self.to]
            .iter()
            .any(|text| typed(text).is_some())
            || self.more()
    }

    fn more(&self) -> bool {
        [
            &self.min_moves,
            &self.max_moves,
            &self.material,
            &self.pieces,
            &self.manoeuvre,
            &self.annotator,
            &self.comment,
        ]
        .iter()
        .any(|text| typed(text).is_some())
    }
}

impl DatabasePage {
    fn typed_filters(&self, cx: &App) -> TypedFilters {
        let read = |input: &Entity<InputState>| input.read(cx).value().to_string();
        TypedFilters {
            player: read(&self.player_input),
            event: read(&self.event_input),
            from: read(&self.from_input),
            to: read(&self.to_input),
            min_moves: read(&self.min_moves_input),
            max_moves: read(&self.max_moves_input),
            material: read(&self.material_input),
            pieces: read(&self.pieces_input),
            manoeuvre: read(&self.manoeuvre_input),
            annotator: read(&self.annotator_input),
            comment: read(&self.comment_input),
        }
    }

    fn kept_filters(&self, cx: &App) -> std::collections::BTreeMap<String, String> {
        let typed_in = [
            ("player", &self.player_input),
            ("event", &self.event_input),
            ("from", &self.from_input),
            ("to", &self.to_input),
            ("minMoves", &self.min_moves_input),
            ("maxMoves", &self.max_moves_input),
            ("material", &self.material_input),
            ("pieces", &self.pieces_input),
            ("manoeuvre", &self.manoeuvre_input),
            ("annotator", &self.annotator_input),
            ("comment", &self.comment_input),
        ]
        .map(|(key, input)| (key, typed(&input.read(cx).value())));
        let chosen = [
            ("side", &self.side_select, "either"),
            ("rating", &self.rating_select, "0"),
            ("speed", &self.speed_select, "any"),
            ("structure", &self.structure_select, "any"),
            ("theme", &self.theme_select, "any"),
        ]
        .map(|(key, select, unset)| {
            let value = select
                .read(cx)
                .selected_value()
                .map(|value| value.to_string());
            (key, value.filter(|value| value != unset))
        });
        typed_in
            .into_iter()
            .chain(chosen)
            .filter_map(|(key, value)| Some((key.to_string(), value?)))
            .collect()
    }

    pub(super) fn restore_filters(
        &mut self,
        kept: &std::collections::BTreeMap<String, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for (key, input) in [
            ("player", &self.player_input),
            ("event", &self.event_input),
            ("from", &self.from_input),
            ("to", &self.to_input),
            ("minMoves", &self.min_moves_input),
            ("maxMoves", &self.max_moves_input),
            ("material", &self.material_input),
            ("pieces", &self.pieces_input),
            ("manoeuvre", &self.manoeuvre_input),
            ("annotator", &self.annotator_input),
            ("comment", &self.comment_input),
        ] {
            if let Some(text) = kept.get(key) {
                input.update(cx, |input, cx| input.set_value(text.clone(), window, cx));
            }
        }
        for (key, select) in [
            ("side", &self.side_select),
            ("rating", &self.rating_select),
            ("speed", &self.speed_select),
            ("structure", &self.structure_select),
            ("theme", &self.theme_select),
        ] {
            if let Some(value) = kept.get(key) {
                select.update(cx, |state, cx| {
                    state.set_selected_value(&SharedString::from(value.clone()), window, cx)
                });
            }
        }
        let value = |key: &str| kept.get(key).map(String::as_str).unwrap_or_default();
        self.side = match value("side") {
            "white" => GameDbSide::White,
            "black" => GameDbSide::Black,
            _ => GameDbSide::Either,
        };
        self.min_elo = value("rating").parse::<u32>().ok().filter(|elo| *elo > 0);
        self.speed = speed_of(value("speed"));
        self.structure = structure_of(value("structure"));
        self.theme = theme_of(value("theme"));
        self.more = self.more_filtered(cx);
    }

    pub(super) fn query(&self, database: String, cx: &App) -> GameDbQueryFields {
        let (offset, limit) = page_window(self.page, self.page_size);
        let query = GameDbQueryFields {
            database,
            min_elo: self.min_elo,
            result: self.result,
            position: self.position.clone(),
            speed: self.speed,
            structure: self.structure,
            theme: self.theme,
            sort: Some(self.sort),
            offset,
            limit,
            ..GameDbQueryFields::default()
        };
        self.typed_filters(cx).applied(self.side, query)
    }

    pub(super) fn filtered(&self, cx: &App) -> bool {
        self.typed_filters(cx).any()
            || self.min_elo.is_some()
            || self.result.is_some()
            || self.position.is_some()
            || self.more_filtered(cx)
    }

    pub(super) fn more_filtered(&self, cx: &App) -> bool {
        self.typed_filters(cx).more()
            || self.speed.is_some()
            || self.structure.is_some()
            || self.theme.is_some()
    }

    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        self.page = 0;
        self.games.clear();
        self.total = 0;
        self.load(cx);
    }

    pub(super) fn edited(&self, cx: &App) -> Option<(u64, i64)> {
        self.shown_database(cx)
            .map(|info| (info.games, info.updated_at))
    }

    pub(super) fn typed(&mut self, cx: &mut Context<Self>) {
        self.typing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(kchess_ui_data::player_search::SEARCH_WAIT)
                .await;
            this.update(cx, |this, cx| {
                let asked = this
                    .database
                    .clone()
                    .map(|database| this.query(database, cx));
                if asked.is_none() || asked != this.asked {
                    this.page = 0;
                    this.load(cx);
                }
            })
            .ok();
        }));
    }

    pub(super) fn load(&mut self, cx: &mut Context<Self>) {
        self.typing = None;
        let filters = self.kept_filters(cx);
        super::store(cx, |kept| kept.filters = filters);
        self.read_from = self.edited(cx);
        self.refused.asking();
        let Some(database) = self.database.clone() else {
            self.asked = None;
            self.loading.stop();
            self.games.clear();
            self.total = 0;
            cx.notify();
            return;
        };
        let query = self.query(database, cx);
        self.asked = Some(query.clone());
        let request = cx.global::<AppCore>().lookup(calls::build(|| {
            Ok(calls::GameDbGames {
                query: GameDbQuery::new(query)?,
            })
        }));
        self.loading.load(
            cx,
            "database",
            |this| &mut this.loading,
            request,
            |this, answer, cx| {
                this.refused
                    .answered(&answer, |this| &mut this.refused, Self::load, cx);
                match answer {
                    Ok(page) => {
                        this.total = usize::try_from(page.total).unwrap_or(usize::MAX);
                        this.games = page.games;
                        let pages = this.total.div_ceil(this.page_size).max(1);
                        if this.page >= pages {
                            this.page = pages - 1;
                            this.load(cx);
                        }
                    }
                    Err(_) => {
                        this.asked = None;
                        this.games.clear();
                        this.total = 0;
                    }
                }
            },
        );
    }

    pub(super) fn choose_result(&mut self, index: usize, cx: &mut Context<Self>) {
        self.result = match index {
            1 => Some(GameDbResult::White),
            2 => Some(GameDbResult::Draw),
            3 => Some(GameDbResult::Black),
            _ => None,
        };
        self.reload(cx);
    }

    pub(super) fn clear_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [
            &self.player_input,
            &self.event_input,
            &self.from_input,
            &self.to_input,
            &self.min_moves_input,
            &self.max_moves_input,
            &self.material_input,
            &self.pieces_input,
            &self.manoeuvre_input,
            &self.annotator_input,
            &self.comment_input,
        ] {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        for (select, value) in [
            (&self.side_select, "either"),
            (&self.rating_select, "0"),
            (&self.speed_select, "any"),
            (&self.structure_select, "any"),
            (&self.theme_select, "any"),
        ] {
            select.update(cx, |state, cx| {
                state.set_selected_value(&SharedString::new_static(value), window, cx)
            });
        }
        self.side = GameDbSide::Either;
        self.min_elo = None;
        self.speed = None;
        self.structure = None;
        self.theme = None;
        self.result = None;
        self.position = None;
        self.reload(cx);
    }
}
