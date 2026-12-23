use std::collections::HashMap;
use std::fmt::Write as _;

use resvg::tiny_skia::{self, PathSegment, Point};
use resvg::usvg::{self, FillRule, LineCap, LineJoin, Node, Paint};

use super::file::{File, Form};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Style {
    Title,
    Heading,
    Mainline,
    Text,
    Small,
}

impl Style {
    pub(super) fn size(self) -> f32 {
        match self {
            Style::Title => 17.,
            Style::Heading => 11.5,
            Style::Mainline | Style::Text => 9.5,
            Style::Small => 7.5,
        }
    }

    pub(super) fn space(self) -> f32 {
        self.size() * 0.26
    }

    fn bold(self) -> bool {
        matches!(self, Style::Title | Style::Heading | Style::Mainline)
    }
}

pub(super) struct Drawn {
    pub width: f32,
    pub form: Form,
}

#[derive(Default)]
pub(super) struct Words(HashMap<(Style, String), Drawn>);

fn channel(value: u8) -> f32 {
    f32::from(value) / 255.
}

fn paint(paint: &Paint, operator: &str, out: &mut String) {
    let stops = match paint {
        Paint::Color(color) => {
            let (red, green, blue) = (color.red, color.green, color.blue);
            return color_of(red, green, blue, operator, out);
        }
        Paint::LinearGradient(gradient) => gradient.stops(),
        Paint::RadialGradient(gradient) => gradient.stops(),
        Paint::Pattern(_) => return,
    };
    if let Some(stop) = stops.get(stops.len() / 2) {
        let color = stop.color();
        color_of(color.red, color.green, color.blue, operator, out);
    }
}

fn color_of(red: u8, green: u8, blue: u8, operator: &str, out: &mut String) {
    let _ = writeln!(
        out,
        "{:.3} {:.3} {:.3} {operator}",
        channel(red),
        channel(green),
        channel(blue)
    );
}

fn outline(path: &tiny_skia::Path, out: &mut String) {
    let mut from = Point::zero();
    for segment in path.segments() {
        let _ = match segment {
            PathSegment::MoveTo(to) => {
                from = to;
                writeln!(out, "{:.2} {:.2} m", to.x, to.y)
            }
            PathSegment::LineTo(to) => {
                from = to;
                writeln!(out, "{:.2} {:.2} l", to.x, to.y)
            }
            PathSegment::QuadTo(by, to) => {
                let toward = |end: Point| {
                    (
                        end.x + (by.x - end.x) * 2. / 3.,
                        end.y + (by.y - end.y) * 2. / 3.,
                    )
                };
                let ((ax, ay), (bx, by)) = (toward(from), toward(to));
                from = to;
                writeln!(
                    out,
                    "{ax:.2} {ay:.2} {bx:.2} {by:.2} {:.2} {:.2} c",
                    to.x, to.y
                )
            }
            PathSegment::CubicTo(first, second, to) => {
                from = to;
                writeln!(
                    out,
                    "{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c",
                    first.x, first.y, second.x, second.y, to.x, to.y
                )
            }
            PathSegment::Close => writeln!(out, "h"),
        };
    }
}

fn draw_path(path: &usvg::Path, out: &mut String) {
    let turned = path.abs_transform();
    let Some(data) = path.data().clone().transform(turned) else {
        return;
    };
    let fill = path.fill();
    let stroke = path.stroke();
    if let Some(fill) = fill {
        paint(fill.paint(), "rg", out);
    }
    if let Some(stroke) = stroke {
        paint(stroke.paint(), "RG", out);
        let (across, down) = turned.get_scale();
        let width = stroke.width().get() * (across + down) / 2.;
        let cap = match stroke.linecap() {
            LineCap::Butt => 0,
            LineCap::Round => 1,
            LineCap::Square => 2,
        };
        let join = match stroke.linejoin() {
            LineJoin::Miter | LineJoin::MiterClip => 0,
            LineJoin::Round => 1,
            LineJoin::Bevel => 2,
        };
        let _ = writeln!(out, "{width:.2} w {cap} J {join} j");
    }
    let even_odd = fill.is_some_and(|fill| fill.rule() == FillRule::EvenOdd);
    let operator = match (fill.is_some(), stroke.is_some(), even_odd) {
        (true, true, true) => "B*",
        (true, true, false) => "B",
        (true, false, true) => "f*",
        (true, false, false) => "f",
        (false, true, _) => "S",
        (false, false, _) => return,
    };
    outline(&data, out);
    let _ = writeln!(out, "{operator}");
}

fn draw_group(group: &usvg::Group, out: &mut String) {
    for node in group.children() {
        match node {
            Node::Group(group) => draw_group(group, out),
            Node::Path(path) if path.is_visible() => draw_path(path, out),
            Node::Text(text) => draw_group(text.flattened(), out),
            Node::Path(_) | Node::Image(_) => {}
        }
    }
}

pub(super) fn picture(svg: &[u8], file: &mut File) -> Result<(Form, f32), String> {
    let tree = crate::game_image::svg_tree(svg)?;
    let mut content = String::new();
    draw_group(tree.root(), &mut content);
    let size = tree.size();
    let form = file
        .form([0., 0., size.width(), size.height()], &content)
        .map_err(|cause| cause.to_string())?;
    Ok((form, size.width()))
}

fn escaped(text: &str) -> String {
    let mut safe = String::new();
    for c in text.chars().filter(|c| !c.is_control()) {
        match c {
            '&' => safe.push_str("&amp;"),
            '<' => safe.push_str("&lt;"),
            '>' => safe.push_str("&gt;"),
            c => safe.push(c),
        }
    }
    safe
}

impl Words {
    pub(super) fn draw<'a>(
        &mut self,
        wanted: impl Iterator<Item = (Style, &'a str)>,
        file: &mut File,
    ) -> Result<(), String> {
        let mut named: Vec<(Style, String)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (style, text) in wanted {
            let key = (style, text.to_string());
            if !self.0.contains_key(&key) && seen.insert(key.clone()) {
                named.push(key);
            }
        }
        if named.is_empty() {
            return Ok(());
        }
        let mut svg = String::from(
            "<svg xmlns='http://www.w3.org/2000/svg' width='1000' height='1000' \
             font-family='serif'>",
        );
        for (index, (style, text)) in named.iter().enumerate() {
            let weight = if style.bold() { 700 } else { 400 };
            let _ = write!(
                svg,
                "<text id='w{index}' font-weight='{weight}' font-size='{}'>{}</text>",
                style.size(),
                escaped(text)
            );
        }
        svg.push_str("</svg>");
        let tree = crate::game_image::svg_tree(svg.as_bytes())?;
        for (index, key) in named.into_iter().enumerate() {
            let Some(Node::Text(text)) = tree.node_by_id(&format!("w{index}")) else {
                continue;
            };
            let mut content = String::new();
            draw_group(text.flattened(), &mut content);
            let (laid_out, inked) = (text.bounding_box(), text.abs_bounding_box());
            let bounds = [
                laid_out.left().min(inked.left()) - 1.,
                laid_out.top().min(inked.top()) - 1.,
                laid_out.right().max(inked.right()) + 1.,
                laid_out.bottom().max(inked.bottom()) + 1.,
            ];
            let form = file
                .form(bounds, &content)
                .map_err(|cause| cause.to_string())?;
            self.0.insert(
                key,
                Drawn {
                    width: laid_out.right(),
                    form,
                },
            );
        }
        Ok(())
    }

    pub(super) fn get(&self, style: Style, text: &str) -> Option<&Drawn> {
        self.0.get(&(style, text.to_string()))
    }

    pub(super) fn any(&self) -> bool {
        !self.0.is_empty()
    }
}
