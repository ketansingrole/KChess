use std::collections::HashMap;
use std::fmt::Write as _;

use kchess_domain::trainer::analysis_tree::Shape;
use kchess_ui::text;
use shakmaty::{Color, File as BoardFile, Piece, Rank, Role, Square};

use self::drawing::{Style, Words};
use self::file::{File, Form};
use self::reading::{Block, Diagram, Game, Word};
use crate::board::looks;
use crate::game::tree::TreeNode;

mod drawing;
mod file;
mod reading;

const PAGE_WIDTH: f32 = 595.28;
const PAGE_HEIGHT: f32 = 841.89;
const MARGIN: f32 = 42.;
const FOOT: f32 = 24.;
const GAP: f32 = 20.;
const COLUMNS: usize = 2;
const COLUMN: f32 = (PAGE_WIDTH - 2. * MARGIN - GAP) / COLUMNS as f32;
const BOTTOM: f32 = PAGE_HEIGHT - MARGIN - FOOT / 2.;
const LINE: f32 = 1.32;
const INDENT: f32 = 10.;
const SQUARE: f32 = 19.;
const BOARD: f32 = SQUARE * 8.;
const AROUND_BOARD: f32 = 9.;
const COORDINATE: f32 = 9.;
const TEXT_AFTER_HEADING: f32 = 48.;
const PRINTED_PIECES: &str = "cburnett";
const DARK_SQUARE: &str = "0.80 0.80 0.80 rg\n";
const BLACK: &str = "0 0 0 rg 0 0 0 RG\n";

const BRUSHES: [(char, &str); 4] = [
    ('G', "0.10 0.45 0.15"),
    ('R', "0.65 0.10 0.10"),
    ('B', "0.10 0.25 0.60"),
    ('Y', "0.75 0.50 0.00"),
];

pub struct Chapter {
    pub name: Option<String>,
    pub pgn: String,
}

pub struct Document {
    pub title: String,
    pub on_the_first_page: bool,
    pub chapters: Vec<Chapter>,
    pub orientation: Color,
}

impl Document {
    pub fn pdf(&self) -> Result<Vec<u8>, String> {
        let mut games = Vec::new();
        for chapter in &self.chapters {
            let root = TreeNode::from_pgn(&chapter.pgn)
                .ok_or_else(|| text::board::THAT_GAME_CANNOT_BE_REPLAYED.to_string())?;
            games.push(self::reading::game(
                &root,
                chapter.name.as_deref(),
                self.orientation,
            ));
        }
        let title = if self.on_the_first_page {
            self::reading::words(&self.title, Style::Title)
        } else {
            Vec::new()
        };
        let mut layout = Layout::new(&games, &title)?;
        layout.title(&title);
        for game in &games {
            layout.game(game);
        }
        layout.finish(&self.title)
    }
}

fn reads_right_to_left(word: &str) -> bool {
    word.chars().any(
        |c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}'),
    )
}

fn as_read<T>(line: &mut [T], right_to_left: impl Fn(&T) -> bool) {
    for run in line.chunk_by_mut(|a, b| right_to_left(a) == right_to_left(b)) {
        if run.first().is_some_and(&right_to_left) {
            run.reverse();
        }
    }
}

struct Layout {
    file: File,
    words: Words,
    pieces: HashMap<Piece, (Form, f32)>,
    pages: Vec<String>,
    column: usize,
    top: f32,
    y: f32,
}

impl Layout {
    fn new(games: &[Game], title: &[Word]) -> Result<Layout, String> {
        let mut file = File::new(PAGE_WIDTH, PAGE_HEIGHT);
        let mut words = Words::default();
        let lines = games.iter().flat_map(|game| {
            game.heading
                .iter()
                .map(Vec::as_slice)
                .chain(game.blocks.iter().map(|block| match block {
                    Block::Lines { words, .. } => words.as_slice(),
                    Block::Diagram(_) => &[],
                }))
        });
        let said = lines
            .flatten()
            .chain(title)
            .map(|word| (word.style, word.text.as_str()));
        let coordinates = ["1", "2", "3", "4", "5", "6", "7", "8"]
            .into_iter()
            .chain(["a", "b", "c", "d", "e", "f", "g", "h"])
            .map(|name| (Style::Small, name));
        words.draw(said.chain(coordinates), &mut file)?;
        if !words.any() {
            return Err(text::board::THE_PDF_COULD_NOT_BE_MADE.to_string());
        }
        let mut pieces = HashMap::new();
        for color in Color::ALL {
            for role in Role::ALL {
                let piece = Piece { color, role };
                let path = looks::piece_path(PRINTED_PIECES, piece);
                let svg = crate::assets::shared(&path)
                    .ok_or_else(|| text::board::THE_PDF_COULD_NOT_BE_MADE.to_string())?;
                pieces.insert(piece, drawing::picture(&svg, &mut file)?);
            }
        }
        Ok(Layout {
            file,
            words,
            pieces,
            pages: vec![String::new()],
            column: 0,
            top: MARGIN,
            y: MARGIN,
        })
    }

    fn left(&self) -> f32 {
        MARGIN + self.column as f32 * (COLUMN + GAP)
    }

    fn draw(&mut self, content: &str) {
        if let Some(page) = self.pages.last_mut() {
            page.push_str(content);
        }
    }

    fn next_column(&mut self) {
        self.column += 1;
        if self.column == COLUMNS {
            self.column = 0;
            self.top = MARGIN;
            self.pages.push(String::new());
        }
        self.y = self.top;
    }

    fn room_for(&mut self, height: f32) {
        if self.y + height > BOTTOM && self.y > self.top {
            self.next_column();
        }
    }

    fn lines<'a>(&self, words: &'a [Word], width: f32) -> Vec<(Vec<&'a Word>, f32)> {
        let mut lines: Vec<(Vec<&Word>, f32)> = Vec::new();
        for word in words {
            let wide = self
                .words
                .get(word.style, &word.text)
                .map_or(0., |drawn| drawn.width);
            let gap = if word.spaced { word.style.space() } else { 0. };
            match lines.last_mut() {
                Some((line, taken)) if *taken + gap + wide <= width => {
                    line.push(word);
                    *taken += gap + wide;
                }
                _ => lines.push((vec![word], wide)),
            }
        }
        for (line, _) in &mut lines {
            as_read(line, |word| reads_right_to_left(&word.text));
        }
        lines
    }

    fn line(&self, words: &[&Word], left: f32, baseline: f32) -> String {
        let mut content = String::new();
        let mut x = left;
        for (index, word) in words.iter().enumerate() {
            let Some(drawn) = self.words.get(word.style, &word.text) else {
                continue;
            };
            if index > 0 && word.spaced {
                x += word.style.space();
            }
            content.push_str(&drawn.form.at(x, baseline, 1.));
            x += drawn.width;
        }
        content
    }

    fn title(&mut self, words: &[Word]) {
        let width = PAGE_WIDTH - 2. * MARGIN;
        let tall = Style::Title.size() * LINE;
        for (line, wide) in self.lines(words, width) {
            let drawn = self.line(
                &line,
                (PAGE_WIDTH - wide) / 2.,
                self.y + Style::Title.size(),
            );
            self.draw(&drawn);
            self.y += tall;
        }
        if !words.is_empty() {
            self.y += tall / 2.;
            self.top = self.y;
        }
    }

    fn paragraph(&mut self, words: &[Word], indent: usize) {
        let inset = INDENT * indent as f32;
        for (line, wide) in self.lines(words, COLUMN - inset) {
            let size = line.iter().map(|word| word.style.size()).fold(0., f32::max);
            self.room_for(size * LINE);
            let left = if line.iter().all(|word| reads_right_to_left(&word.text)) {
                self.left() + COLUMN - wide
            } else {
                self.left() + inset
            };
            let drawn = self.line(&line, left, self.y + size);
            self.draw(&drawn);
            self.y += size * LINE;
        }
    }

    fn game(&mut self, game: &Game) {
        let started = self.y > self.top;
        if started {
            self.y += Style::Heading.size();
        }
        self.room_for(
            TEXT_AFTER_HEADING + game.heading.len() as f32 * Style::Heading.size() * LINE,
        );
        for line in &game.heading {
            self.paragraph(line, 0);
        }
        self.y += Style::Small.size() / 2.;
        for block in &game.blocks {
            match block {
                Block::Lines { words, indent } => {
                    self.paragraph(words, *indent);
                    self.y += 2.;
                }
                Block::Diagram(diagram) => self.diagram(diagram),
            }
        }
    }

    fn diagram(&mut self, diagram: &Diagram) {
        let Ok(fen) = diagram.fen.parse::<shakmaty::fen::Fen>() else {
            return;
        };
        let setup = fen.into_setup();
        self.room_for(BOARD + COORDINATE + 2. * AROUND_BOARD);
        let left = self.left() + (COLUMN - BOARD) / 2.;
        let top = self.y + AROUND_BOARD;
        let white_below = diagram.orientation.is_white();
        let place = |square: Square| {
            let (file, rank) = (u32::from(square.file()), u32::from(square.rank()));
            let (column, row) = if white_below {
                (file, 7 - rank)
            } else {
                (7 - file, rank)
            };
            (left + column as f32 * SQUARE, top + row as f32 * SQUARE)
        };
        let mut content = String::from(DARK_SQUARE);
        for square in Square::ALL.into_iter().filter(|square| square.is_dark()) {
            let (x, y) = place(square);
            let _ = writeln!(content, "{x:.2} {y:.2} {SQUARE} {SQUARE} re");
        }
        content.push_str("f\n");
        for (square, piece) in setup.board {
            if let Some((form, wide)) = self.pieces.get(&piece) {
                let (x, y) = place(square);
                content.push_str(&form.at(x, y, SQUARE / wide));
            }
        }
        for shape in &diagram.shapes {
            shape_on(shape, place, &mut content);
        }
        content.push_str(BLACK);
        let _ = writeln!(content, "0.8 w {left:.2} {top:.2} {BOARD} {BOARD} re S");
        let turn = if setup.turn == diagram.orientation {
            top + BOARD - 7.
        } else {
            top
        };
        let filled = if setup.turn.is_white() { "S" } else { "B" };
        let _ = writeln!(
            content,
            "{:.2} {turn:.2} 7 7 re {filled}",
            left + BOARD + 5.
        );
        for (index, file) in BoardFile::ALL.into_iter().enumerate() {
            let name = file.char().to_string();
            let (x, _) = place(Square::from_coords(file, Rank::First));
            self.coordinate(
                &name,
                x + SQUARE / 2.,
                top + BOARD + COORDINATE,
                &mut content,
            );
            let rank = Rank::ALL[index];
            let (_, y) = place(Square::from_coords(BoardFile::A, rank));
            let name = rank.char().to_string();
            self.coordinate(&name, left - 6., y + SQUARE / 2. + 2.5, &mut content);
        }
        self.draw(&content);
        self.y = top + BOARD + COORDINATE + AROUND_BOARD;
    }

    fn coordinate(&self, name: &str, middle: f32, baseline: f32, content: &mut String) {
        if let Some(drawn) = self.words.get(Style::Small, name) {
            content.push_str(&drawn.form.at(middle - drawn.width / 2., baseline, 1.));
        }
    }

    fn finish(mut self, title: &str) -> Result<Vec<u8>, String> {
        let failed = |cause: std::io::Error| cause.to_string();
        let numbers: Vec<String> = (1..=self.pages.len())
            .map(|page| page.to_string())
            .collect();
        self.words.draw(
            numbers.iter().map(|number| (Style::Small, number.as_str())),
            &mut self.file,
        )?;
        let pages = std::mem::take(&mut self.pages);
        let numbered = pages.len() > 1;
        for (mut page, number) in pages.into_iter().zip(&numbers) {
            if numbered {
                self.coordinate(number, PAGE_WIDTH / 2., PAGE_HEIGHT - FOOT, &mut page);
            }
            self.file.page(&page).map_err(failed)?;
        }
        Ok(self.file.finish(title))
    }
}

fn shape_on(shape: &Shape, place: impl Fn(Square) -> (f32, f32), content: &mut String) {
    let (Ok(from), Ok(to)) = (shape.from.parse(), shape.to.parse()) else {
        return;
    };
    let color = BRUSHES
        .iter()
        .find(|(brush, _)| *brush == shape.brush)
        .map_or("0 0 0", |(_, color)| color);
    let _ = writeln!(content, "{color} RG {color} rg 1.6 w");
    let (x, y) = place(from);
    if from == to {
        let _ = writeln!(
            content,
            "{:.2} {:.2} {:.2} {:.2} re S",
            x + 1.5,
            y + 1.5,
            SQUARE - 3.,
            SQUARE - 3.
        );
        return;
    }
    let middle = SQUARE / 2.;
    let (end_x, end_y) = place(to);
    let (x, y, end_x, end_y) = (x + middle, y + middle, end_x + middle, end_y + middle);
    let long = (end_x - x).hypot(end_y - y);
    let (along, across) = ((end_x - x) / long, (end_y - y) / long);
    let (neck_x, neck_y) = (end_x - along * 6., end_y - across * 6.);
    let _ = writeln!(content, "{x:.2} {y:.2} m {neck_x:.2} {neck_y:.2} l S");
    let _ = writeln!(
        content,
        "{end_x:.2} {end_y:.2} m {:.2} {:.2} l {:.2} {:.2} l f",
        neck_x - across * 3.5,
        neck_y + along * 3.5,
        neck_x + across * 3.5,
        neck_y - along * 3.5
    );
}

#[cfg(test)]
mod tests {
    use super::{Chapter, Document, as_read, reads_right_to_left};
    use shakmaty::Color;

    fn document(chapters: usize) -> Document {
        let pgn = "[White \"Ann\"]\n[Black \"Bob\"]\n\n1. e4 $16 {Takes the centre [%cal Ge2e4][%csl Rd5]} \
                   e5 (1... c5 2. Nf3 {The open Sicilian}) 2. Nf3 {يهاجم البيدق} Nc6 3. Bb5 a6 1-0";
        Document {
            title: "Openings".into(),
            on_the_first_page: true,
            chapters: (0..chapters)
                .map(|index| Chapter {
                    name: Some(format!("Chapter {index}")),
                    pgn: pgn.into(),
                })
                .collect(),
            orientation: Color::White,
        }
    }

    fn pages(pdf: &[u8]) -> usize {
        String::from_utf8_lossy(pdf).matches("/Type/Page/").count()
    }

    #[test]
    fn a_study_fills_as_many_pages_as_it_needs() {
        let short = document(1).pdf().unwrap();
        assert!(short.starts_with(b"%PDF-1.4"));
        assert_eq!(pages(&short), 1);
        let long = document(12).pdf().unwrap();
        assert!(pages(&long) > 1);
        assert!(
            long.len() < 2 * short.len(),
            "words are drawn once and reused"
        );
        if let Some(folder) = std::env::var_os("KCHESS_PDF_FOLDER") {
            std::fs::write(std::path::Path::new(&folder).join("study.pdf"), long).unwrap();
        }
    }

    #[test]
    fn a_game_that_cannot_be_read_makes_no_pdf() {
        let mut wrong = document(1);
        wrong.chapters[0].pgn = "[FEN \"nonsense\"]\n\n1. e4 *".into();
        assert!(wrong.pdf().is_err());
    }

    #[test]
    fn right_to_left_words_run_the_other_way() {
        let mut line = ["Nf3", "يهاجم", "البيدق", "e5"];
        as_read(&mut line, |word| reads_right_to_left(word));
        assert_eq!(line, ["Nf3", "البيدق", "يهاجم", "e5"]);
    }
}
