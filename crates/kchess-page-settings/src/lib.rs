#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

use kchess_hack as _;
use kchess_ui::relabel::Placeholder as _;
use kchess_ui::space;
use kchess_ui::text;

use kchess_ui::{dates, name_dialog, theme};
use kchess_ui_app::{core, loading, log, network, prefs, reviews, setting_notice, settings};
use kchess_ui_board::{board, export, game, microphone, widgets};
use kchess_ui_data::{game_db, puzzle_db, room};
use kchess_ui_nav::{interface_zoom, play_layout};

mod accounts;
mod ai;
mod appearance;
mod data;
pub mod defaults;
mod engine;
pub mod host;
mod lichess_engines;
mod lichess_prefs;
mod rows;
mod speech_model;
mod storage;
mod tablebases;
mod toggles;
pub use toggles::{Quick, TOGGLES, Toggle};
pub mod updates;
mod voice;
mod voice_history;

use rows::*;

use kchess_domain::training::engine_levels;
use kchess_ui_nav::page::PageView;
use std::path::Path;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::slider::{Slider, SliderEvent, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, Icon, IndexPath, Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::{
    AppTheme, Appearance, CloseAction, CoordinateMode, EngineLevel, EngineStatus, PieceAnimation,
    ProfileArea, PromotionMode, SettingsFields, SoundTheme,
};
use kchess_ui::direction::h_flex;
use shakmaty::{Color, Piece, Role};

use crate::board::looks;
use crate::play_layout::{Measured, PAGE_BOTTOM, PAGE_TOP, side_padding};
use crate::settings::{SettingsChanged, SettingsHandle};
use crate::theme::{Palette, radii};
use crate::widgets::Pressable as _;
use crate::widgets::columns;
use kchess_ui::icon;

pub use kchess_ui_nav::sections::{Section, SectionExt, SectionGroup};

pub const APPEARANCES: [(Appearance, kchess_ui::text::Message, &str); 3] = [
    (Appearance::System, text::settings::SYSTEM, "monitor"),
    (Appearance::Light, text::settings::LIGHT, "sun"),
    (Appearance::Dark, text::settings::DARK, "moon"),
];

pub const COORDINATES: [(CoordinateMode, kchess_ui::text::Message); 4] = [
    (CoordinateMode::Inside, text::settings::INSIDE),
    (CoordinateMode::Outside, text::settings::OUTSIDE),
    (CoordinateMode::Squares, text::settings::EVERY_SQUARE),
    (CoordinateMode::None, text::settings::HIDDEN),
];

const ANIMATIONS: [(PieceAnimation, kchess_ui::text::Message); 4] = [
    (PieceAnimation::None, text::settings::OFF),
    (PieceAnimation::Fast, text::settings::FAST),
    (PieceAnimation::Normal, text::settings::NORMAL),
    (PieceAnimation::Slow, text::settings::SLOW),
];

const CLOSES: [(CloseAction, kchess_ui::text::Message); 2] = [
    (CloseAction::Background, text::settings::KEEP_RUNNING),
    (CloseAction::Quit, text::settings::QUIT),
];

const NOTATIONS: [(bool, kchess_ui::text::Message); 2] = [
    (false, text::settings::LETTERS),
    (true, text::settings::SYMBOLS),
];

const PROMOTIONS: [(PromotionMode, kchess_ui::text::Message); 3] = [
    (PromotionMode::Ask, text::settings::ASK_ME),
    (PromotionMode::Queen, text::settings::ALWAYS_QUEEN),
    (PromotionMode::Premove, text::settings::QUEEN_WHEN_PREMOVING),
];

fn items<T: Copy, const N: usize>(
    named: &[(T, text::Message); N],
) -> [(T, text::Message, Option<Icon>); N] {
    named.map(|(value, name)| (value, name, None))
}

fn name_of<T: PartialEq>(named: &[(T, text::Message)], value: T) -> SharedString {
    named
        .iter()
        .find(|(of, _)| *of == value)
        .map(|(_, name)| name.text())
        .unwrap_or_default()
}

fn zoom_hint(cx: &App) -> String {
    let (Some(bigger), Some(smaller)) = (
        kchess_ui::keys::keys(&crate::interface_zoom::ZoomIn, cx),
        kchess_ui::keys::keys(&crate::interface_zoom::ZoomOut, cx),
    ) else {
        return String::new();
    };
    text::settings::and_adjust_it_anywhere(
        &bigger,
        &smaller,
        if cfg!(target_os = "macos") { "." } else { "" },
    )
}

fn kept_section(cx: &App) -> Option<Section> {
    crate::prefs::get(cx)
        .settings_section
        .filter(|section| *section != Section::Appearance)
}

pub fn section_rows(section: Section) -> Vec<text::Message> {
    toggles::titles(section)
        .chain(other_rows(section).iter().copied())
        .collect()
}

pub fn section_keywords(section: Section) -> String {
    section_rows(section)
        .into_iter()
        .map(|row| row.to_string())
        .chain([other_keywords(section).to_string()])
        .collect::<Vec<_>>()
        .join(" ")
}

const CHATGPT: text::Message = text::Message::verbatim("ChatGPT");

fn other_rows(section: Section) -> &'static [text::Message] {
    match section {
        Section::Appearance => &[
            text::settings::THEME,
            text::settings::INTERFACE_SIZE,
            text::settings::LANGUAGE,
            text::settings::BOARD_COORDINATES,
            text::settings::PIECE_ANIMATION,
            text::settings::PIECE_NOTATION,
            text::settings::PIECE_SET,
            text::settings::BOARD_THEME,
        ],
        Section::Themes => &[
            text::settings::APPEARANCE,
            text::settings::LIGHT_MODE_THEME,
            text::settings::DARK_MODE_THEME,
            text::settings::YOUR_OWN_THEMES,
        ],
        Section::Sound => &[text::settings::VOLUME],
        Section::Notifications => &[
            text::settings::TRY_IT,
            text::settings::WHEN_YOU_CLOSE_THE_WINDOW,
        ],
        Section::Gameplay => &[
            text::settings::PAWN_PROMOTION,
            text::settings::COMPUTER_LEVELS,
        ],
        Section::Voice => &[
            text::settings::MICROPHONE_ACCESS,
            text::settings::TEST_YOUR_MICROPHONE,
        ],
        Section::Engine => &[
            text::settings::STATUS,
            text::settings::GAME_REVIEW,
            text::settings::REVIEW_MY_GAMES_AUTOMATICALLY,
        ],
        Section::Ai => &[CHATGPT],
        Section::Online => &[text::settings::CHECK_CORRESPONDENCE_GAMES],
        Section::Storage => &[
            text::settings::LOCAL_SCORES,
            text::settings::SETTINGS_BACKUP,
            text::settings::DIAGNOSTICS,
            text::settings::DELETE_ALL_DATA,
        ],
        Section::Gestures | Section::Analysis | Section::Accounts | Section::Updates => &[],
    }
}

fn other_keywords(section: Section) -> &'static str {
    match section {
        Section::Appearance => "zoom figurine symbols letters colours colors",
        Section::Themes => "app theme colours colors custom",
        Section::Sound => "mute audio",
        Section::Notifications => "alerts background tray menu bar startup login minimize quit",
        Section::Gameplay => "legal dots auto-queen auto next",
        Section::Gestures => "trackpad back forward",
        Section::Voice => "speech",
        Section::Engine => {
            "Stockfish executable download update Lichess engines register this computer Answer analysis requests"
        }
        Section::Analysis => "analysis",
        Section::Ai => "model effort usage coach explain",
        Section::Accounts => {
            "my accounts lichess sign in log in connect disconnect sync tracked Use for online play"
        }
        Section::Online => "",
        Section::Storage => {
            "Offline downloads Data disk space free Downloads Game databases Puzzles voice speech model Stockfish engine endgame tablebases syzygy Accounts downloaded Export diagnostics Clear local scores Reset counters"
        }
        Section::Updates => {
            "version about upgrade Check for updates What's new release notes Website Source code GitHub Report a problem issues bug"
        }
    }
}

const POLL_MINUTES: [(f64, kchess_ui::text::Message); 6] = [
    (0., text::settings::OFF),
    (2., text::settings::N2_MIN),
    (5., text::settings::N5_MIN),
    (15., text::settings::N15_MIN),
    (30., text::settings::N30_MIN),
    (60., text::settings::N1_HOUR),
];

fn poll_row(minutes: f64) -> Option<IndexPath> {
    POLL_MINUTES
        .iter()
        .position(|(choice, _)| *choice == minutes)
        .map(IndexPath::new)
}

const OPTION_MIN: Pixels = px(92.);
const APP_THEME_MIN: Pixels = px(112.);
const OPTION_GAP: Pixels = px(8.);
const CARD_PADDING_AND_BORDER: Pixels = px(42.);
const ROW_PADDING: Pixels = px(8.);

struct Rung {
    id: EngineLevel,
    label: String,
    elo: Option<f64>,
}

fn levels_in_ladder_order_keeping_one(
    ladder: &[EngineLevel],
    levels: &[EngineLevel],
    toggled: EngineLevel,
    on: bool,
) -> Option<Vec<EngineLevel>> {
    let mut next = levels.to_vec();
    next.retain(|level| *level != toggled);
    if on {
        next.push(toggled);
    }
    (!next.is_empty()).then(|| {
        ladder
            .iter()
            .copied()
            .filter(|level| next.contains(level))
            .collect()
    })
}

pub struct SettingsPage {
    section: Section,
    area: Measured,
    scroll: ScrollHandle,
    reveal: Option<Reveal>,
    reveals: u64,
    volume: Entity<SliderState>,
    sound_theme: Entity<SelectState<Vec<SharedString>>>,
    poll: Entity<SelectState<Vec<SharedString>>>,
    zoom: Entity<SelectState<Vec<SharedString>>>,
    zoom_shown: Option<(crate::interface_zoom::Setting, u16, u16)>,
    ai_model: Entity<SelectState<Vec<SharedString>>>,
    ai_effort: Entity<SelectState<Vec<SharedString>>>,
    ai_shown: Option<ai::Shown>,
    ladder: Vec<Rung>,
    engine: Option<EngineStatus>,
    engine_busy: bool,
    test_note: Option<SharedString>,
    test_pending: bool,
    mic_test: Option<voice::MicTest>,
    mic_opening: Option<Task<()>>,
    mic_error: Option<kchess_ui_board::voice::capture::CaptureError>,
    mic: crate::microphone::Host,
    mic_asking: bool,
    free_space: Option<u64>,
    profile_bytes: Option<u64>,
    app_bytes: Option<u64>,
    leftover_bytes: Option<u64>,
    size_reads: crate::loading::Epoch,
    leftovers_busy: bool,
    leftovers_error: Option<kchess_contracts::said::Said>,
    runs_note: Option<kchess_contracts::said::Said>,
    exports: data::Exports,
    voice_history: Option<Entity<voice_history::VoiceHistory>>,
    voice_model: Option<kchess_contracts::voice::Status>,
    voice_model_error: Option<kchess_contracts::said::Said>,
    voice_downloading: bool,
    following_speech: bool,
    tablebases_downloading: bool,
    tablebases: Entity<kchess_ui_app::live::Live<kchess_contracts::calls::TablebaseStatus>>,
    downloads: Entity<kchess_ui_data::downloads::Downloads>,
    tablebase_error: Option<kchess_contracts::said::Said>,
    engine_reads: crate::loading::Epoch,
    lichess_server: Option<kchess_contracts::types::LichessServer>,
    chesscom_input: Entity<gpui_kit::component::input::InputState>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for SettingsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn volume_in_hundredths(slider_step: f32) -> f64 {
    (f64::from(slider_step) * 100.).round() / 100.
}

type Choices = SelectState<Vec<SharedString>>;

const SOUND_THEMES: [(SoundTheme, kchess_ui::text::Message); 5] = [
    (SoundTheme::Standard, text::settings::SOUND_STANDARD),
    (SoundTheme::Piano, text::settings::SOUND_PIANO),
    (SoundTheme::Nes, text::settings::SOUND_NES),
    (SoundTheme::Sfx, text::settings::SOUND_SFX),
    (SoundTheme::Futuristic, text::settings::SOUND_FUTURISTIC),
];

fn sound_theme_row(theme: SoundTheme) -> Option<IndexPath> {
    SOUND_THEMES
        .iter()
        .position(|(choice, _)| *choice == theme)
        .map(IndexPath::new)
}

fn volume_slider(volume: f64) -> SliderState {
    SliderState::new()
        .min(0.)
        .max(1.)
        .step(0.05)
        .default_value(volume as f32)
}

fn level_ladder() -> Vec<Rung> {
    engine_levels::ladder()
        .iter()
        .map(|rung| Rung {
            id: rung.id,
            label: rung.label.clone(),
            elo: rung.elo,
        })
        .collect()
}

impl SettingsPage {
    fn zoom_chosen(
        &mut self,
        state: &Entity<SelectState<Vec<SharedString>>>,
        _: &SelectEvent<Vec<SharedString>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::interface_zoom::{PERCENTS, Setting, choose};
        let row = state.read(cx).selected_index(cx).map(|index| index.row);
        let setting = match row {
            Some(0) | None => Setting::Auto,
            Some(row) => PERCENTS
                .get(row - 1)
                .map_or(Setting::Auto, |p| Setting::Percent(*p)),
        };
        let before = crate::interface_zoom::setting(cx);
        if before == setting {
            return;
        }
        choose(setting, window, cx);
        self.zoom_shown = None;
        self.sync_zoom(window, cx);
        cx.notify();
        let page = cx.entity().downgrade();
        crate::setting_notice::offer(
            text::settings::INTERFACE_SIZE_CHANGED,
            move |window, cx| {
                choose(before, window, cx);
                page.update(cx, |this, cx| {
                    this.zoom_shown = None;
                    this.sync_zoom(window, cx);
                    cx.notify();
                })
                .ok();
            },
            window,
            cx,
        );
    }

    fn settings_changed(
        &mut self,
        handle: &Entity<kchess_ui_app::settings::AppSettings>,
        _: &SettingsChanged,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (volume, poll, sound_theme) = {
            let settings = &handle.read(cx).settings;
            (
                settings.frontend.sound_volume,
                settings.core.correspondence_poll,
                settings.frontend.sound_theme,
            )
        };
        self.volume.update(cx, |state, cx| {
            if (f64::from(state.value().start()) - volume).abs() > 0.001 {
                state.set_value(volume as f32, window, cx);
            }
        });
        self.sound_theme.update(cx, |state, cx| {
            if state.selected_index(cx) != sound_theme_row(sound_theme) {
                state.set_selected_index(sound_theme_row(sound_theme), window, cx);
            }
        });
        self.poll.update(cx, |state, cx| {
            if state.selected_index(cx) != poll_row(poll) {
                state.set_selected_index(poll_row(poll), window, cx);
            }
        });
        cx.notify();
    }

    fn follow_app(
        handle: &Entity<kchess_ui_app::settings::AppSettings>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        vec![
            cx.observe(
                &cx.global::<crate::reviews::ReviewHandle>().0.clone(),
                |_, _, cx| cx.notify(),
            ),
            cx.observe(
                &cx.global::<crate::puzzle_db::PuzzleDbHandle>().0.clone(),
                |this, db, cx| {
                    if this.section == Section::Storage && !db.read(cx).busy(cx) {
                        this.refresh_free_space(cx);
                    }
                    cx.notify()
                },
            ),
            cx.observe(
                &cx.global::<crate::game_db::GameDbHandle>().0.clone(),
                |this, db, cx| {
                    if this.section == Section::Storage && !db.read(cx).busy(cx) {
                        this.refresh_free_space(cx);
                    }
                    cx.notify()
                },
            ),
            cx.observe(&kchess_ui_app::accounts::handle(cx), |_, _, cx| cx.notify()),
            cx.observe(&kchess_ui_app::lichess_engines::handle(cx), |_, _, cx| {
                cx.notify()
            }),
            cx.subscribe_in(handle, window, Self::settings_changed),
        ]
    }

    fn follow_core(
        tablebases: &Entity<kchess_ui_app::live::Live<kchess_contracts::calls::TablebaseStatus>>,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        let page = cx.entity().downgrade();
        let download = kchess_ui_data::downloads::handle(cx);
        vec![
            crate::core::profile_changes(cx, &[ProfileArea::Engine], {
                let page = page.clone();
                move |cx| {
                    page.update(cx, |page, cx| page.engine_changed(cx)).ok();
                }
            }),
            cx.observe(tablebases, |_, _, cx| cx.notify()),
            cx.observe(&download, |this, _, cx| {
                this.follow_speech(cx);
                this.downloads_changed(cx);
            }),
            crate::core::profile_changes(cx, &[ProfileArea::VoiceHistory], {
                let page = page.clone();
                move |cx| {
                    page.update(cx, |page, cx| page.voice_history_changed(cx))
                        .ok();
                }
            }),
            crate::core::profile_changes(cx, &[ProfileArea::VoiceModel], move |cx| {
                page.update(cx, |page, cx| page.voice_model_changed(cx))
                    .ok();
            }),
        ]
    }

    fn chesscom_event(
        &mut self,
        _: &Entity<gpui_kit::component::input::InputState>,
        event: &gpui_kit::component::input::InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            gpui_kit::component::input::InputEvent::PressEnter { .. } => {
                self.add_chesscom(window, cx)
            }
            gpui_kit::component::input::InputEvent::Change => cx.notify(),
            _ => {}
        }
    }

    fn ai_chosen(
        &mut self,
        _: Entity<SelectState<Vec<SharedString>>>,
        _: &SelectEvent<Vec<SharedString>>,
        cx: &mut Context<Self>,
    ) {
        self.save_ai(cx);
    }

    fn volume_changed(
        &mut self,
        _: Entity<SliderState>,
        event: &SliderEvent,
        cx: &mut Context<Self>,
    ) {
        let (SliderEvent::Change(value) | SliderEvent::Release(value)) = event;
        let volume = volume_in_hundredths(value.start());
        crate::settings::change(cx, move |s| s.frontend.sound_volume = volume);
    }

    fn poll_chosen(
        &mut self,
        state: &Entity<SelectState<Vec<SharedString>>>,
        _: &SelectEvent<Vec<SharedString>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let row = state.read(cx).selected_index(cx).map(|index| index.row);
        if let Some(&(minutes, _)) = row.and_then(|row| POLL_MINUTES.get(row)) {
            crate::settings::change(cx, move |s| s.core.correspondence_poll = minutes);
        }
    }

    fn sound_theme_chosen(
        &mut self,
        state: &Entity<SelectState<Vec<SharedString>>>,
        _: &SelectEvent<Vec<SharedString>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let row = state.read(cx).selected_index(cx).map(|index| index.row);
        if let Some(&(theme, _)) = row.and_then(|row| SOUND_THEMES.get(row)) {
            crate::settings::change(cx, move |s| s.frontend.sound_theme = theme);
        }
    }

    fn setting_pickers(
        handle: &Entity<kchess_ui_app::settings::AppSettings>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<SliderState>, Entity<Choices>, Entity<Choices>) {
        let (volume_now, sound_theme_now, poll_now) = {
            let settings = &handle.read(cx).settings;
            (
                settings.frontend.sound_volume,
                settings.frontend.sound_theme,
                settings.core.correspondence_poll,
            )
        };
        let volume = cx.new(|_| volume_slider(volume_now));
        let sound_theme = cx.new(|cx| {
            let row = sound_theme_row(sound_theme_now);
            kchess_ui::relabel::select(labels_of(&SOUND_THEMES), row, window, cx)
        });
        let poll = cx.new(|cx| {
            kchess_ui::relabel::select(labels_of(&POLL_MINUTES), poll_row(poll_now), window, cx)
        });
        (volume, sound_theme, poll)
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> SettingsPage {
        let handle = cx.global::<SettingsHandle>().0.clone();
        let (volume, sound_theme, poll) = Self::setting_pickers(&handle, window, cx);
        let zoom = cx.new(|cx| SelectState::new(Vec::<SharedString>::new(), None, window, cx));
        let ai_model = cx.new(|cx| SelectState::new(Vec::<SharedString>::new(), None, window, cx));
        let ai_effort = cx.new(|cx| {
            kchess_ui::relabel::select(labels_of(&ai::EFFORTS), Some(IndexPath::new(0)), window, cx)
        });
        let chesscom_input = cx.new(|cx| {
            gpui_kit::component::input::InputState::new(window, cx).placeholder_in_language(
                text::settings::CHESS_COM_USERNAME,
                window,
                cx,
            )
        });
        let tablebases = kchess_ui_app::live::Live::new(
            kchess_contracts::calls::TablebaseStatus {},
            "tablebases",
            cx,
        );
        let mut subscriptions = crate::host::follow(cx);
        subscriptions.extend(Self::follow_core(&tablebases, cx));
        subscriptions.extend([
            cx.subscribe_in(&chesscom_input, window, Self::chesscom_event),
            cx.subscribe(&ai_model, Self::ai_chosen),
            cx.subscribe(&ai_effort, Self::ai_chosen),
            cx.subscribe_in(&zoom, window, Self::zoom_chosen),
            cx.observe_window_activation(window, Self::recheck_microphone_permission_on_return),
            cx.subscribe(&volume, Self::volume_changed),
            cx.subscribe_in(&sound_theme, window, Self::sound_theme_chosen),
            cx.subscribe_in(&poll, window, Self::poll_chosen),
        ]);
        subscriptions.extend(Self::follow_app(&handle, window, cx));
        subscriptions.extend(Self::follow_pickers(window, cx));
        let ladder = level_ladder();
        let mut page = SettingsPage {
            section: Section::Appearance,
            area: Measured::default(),
            scroll: ScrollHandle::new(),
            reveal: None,
            reveals: 0,
            volume,
            sound_theme,
            poll,
            zoom,
            zoom_shown: None,
            ai_model,
            ai_effort,
            ai_shown: None,
            ladder,
            engine: None,
            engine_busy: false,
            test_note: None,
            test_pending: false,
            mic_test: None,
            mic_opening: None,
            mic_error: None,
            mic: crate::microphone::host(cx),
            mic_asking: false,
            free_space: None,
            profile_bytes: None,
            app_bytes: None,
            leftover_bytes: None,
            size_reads: crate::loading::Epoch::default(),
            leftovers_busy: false,
            leftovers_error: None,
            runs_note: None,
            exports: data::Exports::default(),
            voice_history: None,
            voice_model: None,
            voice_model_error: None,
            voice_downloading: false,
            following_speech: false,
            tablebases_downloading: false,
            tablebases,
            downloads: kchess_ui_data::downloads::handle(cx),
            tablebase_error: None,
            lichess_server: None,
            engine_reads: crate::loading::Epoch::default(),
            chesscom_input,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        page.sync_zoom(window, cx);
        page.sync_ai(window, cx);
        if let Some(section) = kept_section(cx) {
            page.show(section, cx);
        }
        page
    }

    fn follow_pickers(window: &mut Window, cx: &mut Context<Self>) -> [Subscription; 3] {
        [
            cx.observe_in(
                &kchess_ui_board::ai::handle(cx),
                window,
                |this, _, window, cx| {
                    this.sync_ai(window, cx);
                    cx.notify();
                },
            ),
            cx.observe_global_in::<crate::prefs::Preferences>(window, |this, window, cx| {
                this.sync_zoom(window, cx);
            }),
            cx.observe_window_bounds(window, |this, window, cx| this.sync_zoom(window, cx)),
        ]
    }

    fn recheck_microphone_permission_on_return(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if window.is_window_active() && self.section == Section::Voice {
            self.refresh_microphone(cx);
        }
    }

    pub fn section(&self) -> Section {
        self.section
    }

    pub fn show(&mut self, section: Section, cx: &mut Context<Self>) {
        if section != Section::Voice {
            self.stop_mic_test(cx);
        }
        self.section = section;
        crate::prefs::set(
            cx,
            crate::prefs::ViewPreference::SettingsSection(Some(section)),
        );
        self.reveal = None;
        self.scroll.set_offset(Point::default());
        if section == Section::Voice {
            self.refresh_microphone(cx);
            match &self.voice_history {
                Some(history) => history.update(cx, |history, cx| history.load(cx)),
                None => {
                    self.voice_history = Some(cx.new(voice_history::VoiceHistory::new));
                }
            }
        }
        if matches!(section, Section::Engine | Section::Storage) {
            self.refresh_engine(cx);
        }
        if section == Section::Engine {
            kchess_ui_app::lichess_engines::handle(cx)
                .update(cx, |engines, cx| engines.refresh(cx));
        }
        if matches!(section, Section::Accounts | Section::Storage) {
            kchess_ui_app::accounts::handle(cx).update(cx, |accounts, cx| accounts.refresh(cx));
        }
        if section == Section::Ai {
            kchess_ui_board::ai::handle(cx).update(cx, |ai, cx| ai.refresh(cx));
        }
        if section == Section::Updates && self.lichess_server.is_none() {
            self.read_lichess_server(cx);
        }
        if section == Section::Storage {
            self.voice_model_error = None;
            self.refresh_voice_model(cx);
            self.tablebase_error = None;
            self.refresh_tablebases(cx);
            self.refresh_free_space(cx);
            let db = cx.global::<crate::puzzle_db::PuzzleDbHandle>().0.clone();
            db.update(cx, |db, cx| db.refresh(cx));
        }
        cx.notify();
    }

    fn engine_changed(&mut self, cx: &mut Context<Self>) {
        if matches!(self.section, Section::Engine | Section::Storage) {
            self.refresh_engine(cx);
        }
    }

    fn voice_history_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(history) = &self.voice_history {
            history.update(cx, |history, cx| history.load(cx));
        }
    }

    fn sync_zoom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::interface_zoom::{PERCENTS, Setting, auto_for, largest_for};
        let shown = (
            crate::interface_zoom::setting(cx),
            auto_for(window, cx),
            largest_for(window, cx),
        );
        if self.zoom_shown == Some(shown) {
            return;
        }
        self.zoom_shown = Some(shown);
        let (setting, auto, largest) = shown;
        let items: Vec<SharedString> =
            std::iter::once(text::settings::auto_2(auto.min(largest)).into())
                .chain(
                    PERCENTS
                        .iter()
                        .filter(|percent| **percent <= largest)
                        .map(|percent| format!("{percent}%").into()),
                )
                .collect();
        let row = match setting {
            Setting::Auto => 0,
            Setting::Percent(percent) => PERCENTS
                .iter()
                .position(|step| *step == percent.min(largest))
                .map_or(0, |index| index + 1),
        };
        self.zoom.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            select.set_selected_index(Some(IndexPath::new(row)), window, cx);
        });
    }

    fn inner_width(&self, window: &Window) -> Pixels {
        let page = self.area.size().width;
        let page = if page > px(0.) {
            page
        } else {
            window.viewport_size().width
        };
        page - side_padding(window) * 2. - CARD_PADDING_AND_BORDER - ROW_PADDING
    }

    fn narrow(&self) -> bool {
        let width = self.area.size().width;
        width > px(0.) && kchess_ui_nav::size_class::SizeClass::of(width).is_compact()
    }

    pub fn reveal(&mut self, section: Section, title: &'static str, cx: &mut Context<Self>) {
        self.show(section, cx);
        let fade = !cx.reduce_motion();
        let lit = if fade {
            REVEAL_LIT + REVEAL_FADE
        } else {
            REVEAL_LIT
        };
        self.reveals += 1;
        let task = kchess_ui_app::timer::after(lit, cx, |this, cx| {
            this.reveal = None;
            cx.notify();
        });
        self.reveal = Some(Reveal {
            title,
            pin: std::rc::Rc::new(std::cell::Cell::new(Pin::Start)),
            scroll: self.scroll.clone(),
            serial: self.reveals,
            fade,
            _fade: task,
        });
        cx.notify();
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn revealed(&self) -> Option<&'static str> {
        self.reveal.as_ref().map(|reveal| reveal.title)
    }

    fn rows(&self) -> Rows {
        Rows {
            narrow: self.narrow(),
            reveal: self.reveal.as_ref().map(Reveal::mark),
            rows: Vec::new(),
            shown: std::cell::OnceCell::new(),
        }
    }
}

impl SettingsPage {
    fn gameplay(&self, settings: &SettingsFields, window: &Window, palette: &Palette) -> Div {
        let frontend = &settings.frontend;
        let levels = settings.core.engine_levels.clone();
        let ladder_ids: Vec<EngineLevel> = self.ladder.iter().map(|rung| rung.id).collect();
        let (count, width) = columns(self.inner_width(window), px(192.), px(24.));
        let checkboxes = h_flex()
            .flex_wrap()
            .gap_x(space::XXL)
            .gap_y(space::M)
            .children(self.ladder.iter().map(|rung| {
                let on = levels.contains(&rung.id);
                let id = rung.id;
                let ladder_ids = ladder_ids.clone();
                Checkbox::new(SharedString::from(format!("level-{}", rung.label)))
                    .w(width - px(0.01) * count as f32)
                    .checked(on)
                    .disabled(on && levels.len() == 1)
                    .label(rung.label.clone())
                    .child(widgets::caption(
                        match rung.elo {
                            Some(elo) if elo != 0. => format!("~{elo}"),
                            _ => text::FULL_STRENGTH.into(),
                        },
                        palette,
                    ))
                    .on_click(move |checked, _, cx| {
                        let checked = *checked;
                        let ladder_ids = ladder_ids.clone();
                        crate::settings::change(cx, move |s| {
                            if let Some(levels) = levels_in_ladder_order_keeping_one(
                                &ladder_ids,
                                &s.core.engine_levels,
                                id,
                                checked,
                            ) {
                                s.core.engine_levels = levels;
                            }
                        });
                    })
            }));
        let mut rows = self
            .rows()
            .switch("legal-moves", settings, true, palette)
            .switch("premove", settings, true, palette)
            .switch("confirm-move", settings, true, palette)
            .row(
                text::settings::PAWN_PROMOTION,
                None,
                choice(
                    "promotion",
                    &items(&PROMOTIONS),
                    frontend.promotion,
                    |s, value| s.frontend.promotion = value,
                    palette,
                ),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::Promotion,
                    settings,
                    |d| name_of(&PROMOTIONS, d.frontend.promotion),
                )),
                palette,
            )
            .stacked(
                text::settings::COMPUTER_LEVELS.as_str(),
                Some(text::settings::APPROXIMATE_ENGINE_RATINGS.as_str()),
                checkboxes,
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::EngineLevels,
                    settings,
                    |d| text::settings::levels(d.core.engine_levels.len()).into(),
                )),
                palette,
            );
        for id in ["opening-names", "blindfold", "zen-mode", "puzzle-next"] {
            rows = rows.switch(id, settings, true, palette);
        }
        rows.card(palette)
    }

    fn gestures(&self, settings: &SettingsFields, palette: &Palette) -> Div {
        let frontend = &settings.frontend;
        self.rows()
            .switch("swipe-navigation", settings, true, palette)
            .switch(
                "swipe-indicator",
                settings,
                frontend.swipe_navigation,
                palette,
            )
            .card(palette)
    }

    fn online(&self, settings: &SettingsFields, palette: &Palette) -> Div {
        self.rows()
            .switch("receive-challenges", settings, true, palette)
            .switch("online-chat", settings, true, palette)
            .row(
                text::settings::CHECK_CORRESPONDENCE_GAMES,
                Some(text::settings::ONLY_WHILE_KCHESS_IS_OPEN.into()),
                widgets::setting_field(
                    Select::new(&self.poll)
                        .accessibility_label(text::settings::CHECK_CORRESPONDENCE_GAMES),
                ),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::CorrespondencePoll,
                    settings,
                    |d| name_of(&POLL_MINUTES, d.core.correspondence_poll),
                )),
                palette,
            )
            .card(palette)
    }

    fn analysis(&self, settings: &SettingsFields, palette: &Palette) -> Div {
        self.rows()
            .switch("cloud-eval", settings, true, palette)
            .card(palette)
    }

    fn sound(&self, settings: &SettingsFields, palette: &Palette) -> Div {
        let frontend = &settings.frontend;
        self.rows()
            .switch("sound", settings, true, palette)
            .row(
                text::settings::SOUND_THEME,
                None,
                widgets::setting_field(
                    Select::new(&self.sound_theme)
                        .disabled(!frontend.sound_enabled)
                        .accessibility_label(text::settings::SOUND_THEME),
                ),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::SoundTheme,
                    settings,
                    |d| name_of(&SOUND_THEMES, d.frontend.sound_theme),
                )),
                palette,
            )
            .row(
                text::settings::VOLUME,
                Some(format!("{}%", (frontend.sound_volume * 100.).round()).into()),
                widgets::setting_field(
                    Slider::new(&self.volume)
                        .disabled(!frontend.sound_enabled)
                        .accessibility_label(text::settings::VOLUME),
                ),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::SoundVolume,
                    settings,
                    |d| format!("{}%", (d.frontend.sound_volume * 100.).round()).into(),
                )),
                palette,
            )
            .card(palette)
    }

    fn send_test(&mut self, cx: &mut Context<Self>) {
        const DELAY: u64 = 5;
        self.test_pending = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            for left in (1..=DELAY).rev() {
                this.update(cx, |this, cx| {
                    this.test_note =
                        Some(text::settings::switch_to_another_app_now_sending(left).into());
                    cx.notify();
                })
                .ok();
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
            }
            this.update(cx, |this, cx| {
                let outcome = kchess_ui_app::notifications::announce(
                    kchess_ui_app::notifications::Announcement {
                        kind: kchess_contracts::types::NotificationKind::Test,
                        title: text::settings::KCHESS_NOTIFICATIONS.into(),
                        body: text::settings::THIS_IS_HOW_GAME_ALERTS_WILL.into(),
                        link: kchess_contracts::types::NotificationLink::None,
                        key: None,
                    },
                    cx,
                );
                use kchess_ui_app::notifications::Outcome;
                this.test_note = Some(
                    match outcome {
                        Outcome::InApp => text::settings::SHOWN_INSIDE_KCHESS_SWITCH_TO_ANOTHER,
                        Outcome::System => text::settings::SENT_IF_NOTHING_APPEARED_CHECK_KCHESS,
                        Outcome::Disabled => text::settings::NOTIFICATIONS_ARE_TURNED_OFF,
                        Outcome::CategoryOff => text::settings::THAT_KIND_OF_NOTIFICATION_IS_TURNED,
                        Outcome::WindowState | Outcome::Redundant => {
                            text::settings::ALERTS_ARE_OFF_FOR_THE_CURRENT
                        }
                    }
                    .into(),
                );
                this.test_pending = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn background(&self, settings: &SettingsFields, palette: &Palette, cx: &App) -> Div {
        let frontend = &settings.frontend;
        let shown = kchess_ui_app::background::chosen(frontend.close_action);
        let hint = (shown == CloseAction::Background
            && !kchess_ui_app::background::keeps_running_with(
                frontend.close_action,
                crate::host::tray_shown(cx),
            ))
        .then(|| {
            if crate::host::tray_unavailable(cx).is_some() {
                text::settings::NO_SYSTEM_TRAY_WAS_FOUND_SO.text()
            } else {
                text::settings::QUITS_WHILE_THE_TRAY_ICON_IS.text()
            }
        });
        let mut rows = self
            .rows()
            .row(
                text::settings::WHEN_YOU_CLOSE_THE_WINDOW,
                hint,
                choice(
                    "close-action",
                    &items(&CLOSES),
                    shown,
                    |s, value| {
                        s.frontend.close_action =
                            if kchess_ui_app::background::chosen(CloseAction::Default) == value {
                                CloseAction::Default
                            } else {
                                value
                            };
                    },
                    palette,
                ),
                Some(defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::CloseAction,
                    settings,
                    |d| {
                        name_of(
                            &CLOSES,
                            kchess_ui_app::background::chosen(d.frontend.close_action),
                        )
                    },
                )),
                palette,
            )
            .switch("show-tray", settings, true, palette);
        if kchess_ui_app::background::opens_at_login_here() {
            rows = rows.switch("open-at-login", settings, true, palette);
        }
        rows.card(palette)
    }

    fn notifications(
        &self,
        settings: &SettingsFields,
        palette: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let frontend = &settings.frontend;
        let enabled = frontend.notifications_enabled;
        let mut rows = self.rows().switch("notifications", settings, true, palette);
        for id in [
            "notify-active",
            "notify-background",
            "notify-opponent",
            "notify-low-time",
            "notify-games",
            "notify-computer",
            "notify-challenges",
            "notify-following",
            "notify-sound",
        ] {
            rows = rows.switch(id, settings, enabled, palette);
        }
        rows.row(
            text::settings::TRY_IT,
            Some(
                self.test_note
                    .clone()
                    .unwrap_or_else(|| text::settings::SENDS_A_SAMPLE_IN_5_SECONDS.into()),
            ),
            h_flex()
                .gap(space::S)
                .child(
                    Button::new("notify-system")
                        .ghost()
                        .icon(icon("settings-2"))
                        .label(text::settings::SYSTEM_SETTINGS)
                        .on_click(cx.listener(|this, _, _, cx| {
                            let url = if cfg!(target_os = "macos") {
                                Some("x-apple.systempreferences:com.apple.Notifications-Settings.extension")
                            } else if cfg!(target_os = "windows") {
                                Some("ms-settings:notifications")
                            } else {
                                None
                            };
                            match url {
                                Some(url) => cx.open_url(url),
                                None => {
                                    this.test_note = Some(
                                        text::settings::OPEN_YOUR_SYSTEM_NOTIFICATION_SETTINGS_AND.into(),
                                    );
                                    cx.notify();
                                }
                            }
                        })),
                )
                .child(
                    Button::new("notify-test")
                        .outline()
                        .icon(icon("bell-ring"))
                        .label(text::settings::SEND_TEST)
                        .disabled(self.test_pending)
                        .on_click(cx.listener(|this, _, _, cx| this.send_test(cx))),
                ),
            None,
            palette,
        )
        .card(palette)
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let handle = cx.global::<SettingsHandle>().0.clone();
        let state = handle.read(cx);
        let settings = state.settings.clone();
        let body = match self.section {
            Section::Appearance => self.appearance(&settings, window, &palette, cx),
            Section::Themes => self.themes(
                &settings,
                &state.custom_themes,
                appearance::own_themes(&state.themes_dir, &state.theme_problems, &palette),
                kchess_ui::contrast::high(cx),
                window,
                &palette,
            ),
            Section::Gameplay => self.gameplay(&settings, window, &palette),
            Section::Gestures => self.gestures(&settings, &palette),
            Section::Online => self.online(&settings, &palette),
            Section::Analysis => self.analysis(&settings, &palette),
            Section::Ai => self.ai_section(cx, &palette),
            Section::Sound => self.sound(&settings, &palette),
            Section::Notifications => v_flex()
                .gap(space::L)
                .child(self.notifications(&settings, &palette, cx))
                .child(self.background(&settings, &palette, cx)),
            Section::Engine => self.engine(&settings, cx, &palette),
            Section::Updates => self.updates(&settings, cx, &palette),
            Section::Accounts => v_flex()
                .gap(space::L)
                .child(self.accounts(cx, &palette))
                .child(self.chesscom_accounts(cx, &palette)),
            Section::Voice => self.voice(&settings, cx, &palette),
            Section::Storage => self.storage(cx, &palette),
        };
        div()
            .id("settings-page")
            .test_support()
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(self.area.probe(cx))
            .child(
                v_flex()
                    .pt(PAGE_TOP)
                    .pb(PAGE_BOTTOM)
                    .px(side_padding(window))
                    .child(body),
            )
    }
}

impl PageView for SettingsPage {
    const PAGE: kchess_ui_nav::page::Page = kchess_ui_nav::page::Page::Settings;

    type Action = std::convert::Infallible;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        SettingsPage::new(window, cx)
    }

    fn location(&self, _cx: &App) -> Option<SharedString> {
        Some(self.section().label().into())
    }

    fn hidden(this: &Entity<Self>, _window: &mut Window, cx: &mut App) {
        this.update(cx, |settings, cx| settings.stop_mic_test(cx));
    }

    fn opened_by() -> Option<Box<dyn gpui_kit::Action>> {
        Some(Box::new(kchess_ui_nav::page::OpenSettings))
    }

    fn follow(
        &mut self,
        link: kchess_ui_nav::link::Link,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if link == kchess_ui_nav::link::Link::DownloadStockfish {
            self.show(Section::Engine, cx);
            self.install_engine_with_room(window, cx);
        }
    }
}

fn labels_of<T>(
    choices: &'static [(T, kchess_ui::text::Message)],
) -> impl Fn(&App) -> Vec<SharedString> + 'static
where
    T: 'static,
{
    move |_| {
        choices
            .iter()
            .map(|(_, label)| SharedString::from(*label))
            .collect()
    }
}

#[cfg(test)]
mod tests;
