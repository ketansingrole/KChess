use super::*;
use crate::space;
use crate::text;
use crate::theme::font;
use crate::theme::font::TextRole as _;
use crate::theme::icon_size;
use kchess_domain::variant::Variant;

#[derive(Clone)]
pub struct Choice {
    pub value: SharedString,
    pub label: SharedString,
}

impl gpui_kit::component::searchable_list::SearchableListItem for Choice {
    type Value = SharedString;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &SharedString {
        &self.value
    }
}

impl Choice {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Choice {
        Choice {
            value: value.into(),
            label: label.into(),
        }
    }

    pub fn list<L: Clone + Into<SharedString>>(items: &[(&str, L)]) -> Vec<Choice> {
        items
            .iter()
            .map(|(value, label)| Choice::new(*value, label.clone()))
            .collect()
    }

    pub fn variants() -> Vec<Choice> {
        Variant::ALL
            .iter()
            .map(|variant| Choice::new(variant.as_str(), text::variant_named(*variant)))
            .collect()
    }
}

pub enum CardPicture {
    Board(AnyView),
    Image(std::sync::Arc<RenderImage>),
}

#[derive(IntoElement)]
pub struct StudyCard {
    pub id: String,
    pub name: String,
    pub picture: Option<CardPicture>,
    pub location: String,
    pub description: Option<String>,
    pub edited: Option<String>,
    pub rows: usize,
    pub menu: Option<AnyElement>,
    pub action: AnyElement,
    pub width: Pixels,
    pub on_open: OpenHandler,
    pub found: Vec<String>,
}

impl RenderOnce for StudyCard {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        study_card(self, cx.global::<Palette>())
    }
}

pub fn card_picture_corners() -> Corners<Pixels> {
    let top = radii::BOX - px(1.);
    Corners {
        top_left: top,
        top_right: top,
        bottom_right: px(0.),
        bottom_left: px(0.),
    }
}

fn study_card(card: StudyCard, palette: &Palette) -> AnyElement {
    let (width, open) = (card.width, card.on_open.clone());
    let open_title = open.clone();
    let words: Vec<&str> = card.found.iter().map(String::as_str).collect();
    let lit = |text: String| {
        let found = crate::quick_pick::found(&text, &words, crate::quick_pick::lower);
        highlighted(text, &found, palette)
    };
    let row = |text: Option<StyledText>| {
        div()
            .h(px(15.))
            .text_size(font::SMALL)
            .text_color(palette.text_muted)
            .truncate()
            .children(text)
    };
    let mut details = vec![
        row(Some(StyledText::new(card.location))),
        row(card.description.map(lit)),
        row(card.edited.map(StyledText::new)),
    ];
    details.truncate(card.rows);
    v_flex()
        .id(SharedString::from(format!("card-{}", card.id)))
        .w(width)
        .overflow_hidden()
        .border_1()
        .border_color(palette.border)
        .rounded(radii::BOX)
        .bg(palette.elevated)
        .child(
            div()
                .id(SharedString::from(format!("card-picture-{}", card.id)))
                .test_support()
                .role(Role::Button)
                .keyboard_focus(palette.primary)
                .aria_label(text::open_named(&card.name))
                .w_full()
                .aspect_ratio(1.)
                .flex()
                .items_center()
                .justify_center()
                .rounded_t(card_picture_corners().top_left)
                .bg(palette.bg)
                .cursor_pointer()
                .on_click(move |_, window, cx| open(window, cx))
                .child(match card.picture {
                    Some(CardPicture::Board(board)) => {
                        let mut style = StyleRefinement::default();
                        style.size.width = Some(relative(1.).into());
                        style.size.height = Some(relative(1.).into());
                        div()
                            .size_full()
                            .child(board.cached(style))
                            .into_any_element()
                    }
                    Some(CardPicture::Image(image)) => img(image)
                        .size_full()
                        .object_fit(ObjectFit::Contain)
                        .into_any_element(),
                    None => icon("library-big")
                        .size(icon_size::GIANT)
                        .text_color(palette.text_muted)
                        .into_any_element(),
                }),
        )
        .child(
            v_flex()
                .flex_1()
                .p(space::M)
                .gap(space::S)
                .child(
                    h_flex()
                        .items_start()
                        .gap(space::S)
                        .child(
                            div()
                                .id(SharedString::from(format!("card-name-{}", card.id)))
                                .test_support()
                                .role(Role::Button)
                                .keyboard_focus(palette.primary)
                                .aria_label(card.name.clone())
                                .flex_1()
                                .min_w_0()
                                .min_h(px(44.))
                                .text_title()
                                .line_height(relative(1.4))
                                .line_clamp(2)
                                .text_ellipsis()
                                .cursor_pointer()
                                .on_click(move |_, window, cx| open_title(window, cx))
                                .child(lit(card.name)),
                        )
                        .children(card.menu),
                )
                .child(v_flex().gap(space::S).children(details))
                .child(div().mt_auto().pt(space::XS).child(card.action)),
        )
        .into_any_element()
}

pub fn add_card(
    id: &'static str,
    label: &'static str,
    width: Pixels,
    palette: &Palette,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let hover = palette.elevated;
    v_flex()
        .id(id)
        .test_support()
        .role(Role::Button)
        .keyboard_focus(palette.primary)
        .aria_label(label)
        .w(width)
        .min_h(px(160.))
        .items_center()
        .justify_center()
        .gap(space::S)
        .rounded(radii::BOX)
        .border_1()
        .border_dashed()
        .border_color(palette.border_accented)
        .text_color(palette.text_muted)
        .cursor_pointer()
        .hover(move |card| card.bg(hover))
        .on_click(on_click)
        .child(icon("plus").size(icon_size::XL))
        .child(
            div()
                .text_size(font::BODY)
                .font_weight(FontWeight::MEDIUM)
                .child(label),
        )
}
