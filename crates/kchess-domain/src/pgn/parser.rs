use super::*;

pub(super) struct Frame {
    pub(super) parent: usize,
    pub(super) root: bool,
    pub(super) node: Option<usize>,
    pub(super) starting_comments: Option<Vec<String>>,
}

impl Frame {
    pub(super) fn root() -> Frame {
        Frame {
            parent: 0,
            root: true,
            node: None,
            starting_comments: None,
        }
    }
}

pub(super) struct Frames {
    pub(super) root: Frame,
    pub(super) rest: Vec<Frame>,
}

impl Frames {
    pub(super) fn new() -> Frames {
        Frames {
            root: Frame::root(),
            rest: Vec::new(),
        }
    }

    pub(super) fn reset(&mut self) {
        self.root = Frame::root();
        self.rest.clear();
    }

    pub(super) fn current(&self) -> &Frame {
        self.rest.last().unwrap_or(&self.root)
    }

    pub(super) fn current_mut(&mut self) -> &mut Frame {
        self.rest.last_mut().unwrap_or(&mut self.root)
    }

    pub(super) fn at_root(&self) -> bool {
        self.rest.is_empty()
    }

    pub(super) fn push(&mut self, frame: Frame) {
        self.rest.push(frame)
    }

    pub(super) fn pop(&mut self) {
        let _ = self.rest.pop();
    }
}

#[derive(PartialEq, Clone, Copy)]
pub(super) enum State {
    Bom,
    Pre,
    Headers,
    Moves,
    Comment,
}

pub(crate) fn match_header(line: &str) -> Option<(&str, &str, &str)> {
    let start = line.len() - line.trim_start_matches(js::is_space).len();
    let b = line.as_bytes();
    if b.get(start) != Some(&b'[') {
        return None;
    }
    let name_start = start + 1;
    if !b.get(name_start)?.is_ascii_alphanumeric() {
        return None;
    }
    let name = &line[name_start..];
    let name_len = name
        .bytes()
        .take_while(|&c| c.is_ascii_alphanumeric() || b"_+#=:-".contains(&c))
        .count();
    let (name, after) = name.split_at(name_len);
    let quoted = after.trim_start_matches(js::is_space);
    if quoted.len() == after.len() {
        return None;
    }
    let value = quoted.strip_prefix('"')?;
    let mut bytes = value.bytes().enumerate();
    let value_len = loop {
        match bytes.next()? {
            (at, b'"') => break at,
            (_, b'\\') if !matches!(bytes.next()?, (_, b'"' | b'\\')) => return None,
            _ => {}
        }
    };
    let (value, closing) = value.split_at(value_len);
    Some((name, value, closing.strip_prefix("\"]")?))
}

pub(super) fn file_at(b: &[u8], i: usize) -> bool {
    b.get(i).is_some_and(|c| (b'a'..=b'h').contains(c))
}

pub(super) fn rank_at(b: &[u8], i: usize) -> bool {
    b.get(i).is_some_and(|c| (b'1'..=b'8').contains(c))
}

pub(super) fn byte_in(b: &[u8], i: usize, set: &[u8]) -> bool {
    b.get(i).is_some_and(|c| set.contains(c))
}

pub(super) fn dash_at(b: &[u8], i: usize) -> Option<usize> {
    match b.get(i..) {
        Some([b'-', ..]) => Some(1),
        Some([0xE2, 0x80, 0x93 | 0x94, ..]) => Some(3),
        _ => None,
    }
}

pub(super) fn check_suffix(b: &[u8], i: usize) -> usize {
    if byte_in(b, i, b"+#") { i + 1 } else { i }
}

pub(super) fn match_san(b: &[u8], p: usize) -> Option<usize> {
    const PROMOTION: &[u8] = b"nbrqkNBRQK";
    let choices = |present: bool| {
        if present {
            &[true, false][..]
        } else {
            &[false][..]
        }
    };
    for &piece in choices(byte_in(b, p, b"NBKRQ")) {
        let i0 = p + usize::from(piece);
        for &file in choices(file_at(b, i0)) {
            let i1 = i0 + usize::from(file);
            for &rank in choices(rank_at(b, i1)) {
                let i2 = i1 + usize::from(rank);
                for &separator in choices(byte_in(b, i2, b"-x")) {
                    let i3 = i2 + usize::from(separator);
                    if file_at(b, i3) && rank_at(b, i3 + 1) {
                        let mut end = i3 + 2;
                        if b.get(end) == Some(&b'=') && byte_in(b, end + 1, PROMOTION) {
                            end += 2;
                        } else if byte_in(b, end, PROMOTION) {
                            end += 1;
                        }
                        return Some(check_suffix(b, end));
                    }
                }
            }
        }
    }
    None
}

pub(super) fn tokens(line: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut pos = 0;
    std::iter::from_fn(move || {
        let (start, end) = next_token(line, pos)?;
        (end > pos).then(|| {
            pos = end;
            (start, end)
        })
    })
}

pub(super) fn next_token(line: &str, pos: usize) -> Option<(usize, usize)> {
    let b = line.as_bytes();
    let castle_letter = |i: usize| byte_in(b, i, b"O0o");
    for (p, &c) in b.iter().enumerate().skip(pos) {
        if !(c.is_ascii_alphanumeric() || b"-@{;$?!()*".contains(&c)) {
            continue;
        }
        if let Some(end) = match_san(b, p) {
            return Some((p, end));
        }
        let at = if byte_in(b, p, b"pnbrqkPNBRQK") && b.get(p + 1) == Some(&b'@') {
            Some(p + 2)
        } else if c == b'@' {
            Some(p + 1)
        } else {
            None
        };
        if let Some(i) = at.filter(|&i| file_at(b, i) && rank_at(b, i + 1)) {
            return Some((p, check_suffix(b, i + 2)));
        }
        if castle_letter(p)
            && let Some(d) = dash_at(b, p + 1)
            && castle_letter(p + 1 + d)
        {
            let mut end = p + 2 + d;
            if let Some(d2) = dash_at(b, end)
                && castle_letter(end + d2)
            {
                end += d2 + 1;
            }
            return Some((p, check_suffix(b, end)));
        }
        let rest = b.get(p..).unwrap_or_default();
        for literal in [&b"--"[..], b"Z0", b"0000", b"@@@@", b"{", b";"] {
            if rest.starts_with(literal) {
                return Some((p, p + literal.len()));
            }
        }
        if c == b'$' {
            let digits = rest
                .get(1..)
                .unwrap_or_default()
                .iter()
                .take(4)
                .take_while(|d| d.is_ascii_digit())
                .count();
            if digits > 0 {
                return Some((p, p + 1 + digits));
            }
        }
        if c == b'?' || c == b'!' {
            return Some((p, p + if byte_in(b, p + 1, b"?!") { 2 } else { 1 }));
        }
        if b"()*".contains(&c) {
            return Some((p, p + 1));
        }
        if let Some(d) = dash_at(b, p + 1)
            && ((c == b'1' && b.get(p + 1 + d) == Some(&b'0'))
                || (c == b'0' && b.get(p + 1 + d) == Some(&b'1')))
        {
            return Some((p, p + 2 + d));
        }
        if rest.starts_with(b"1/2")
            && let Some(d) = dash_at(b, p + 3)
            && b.get(p + 3 + d..p + 6 + d) == Some(&b"1/2"[..])
        {
            return Some((p, p + 6 + d));
        }
    }
    None
}

pub(super) struct Parser {
    pub(super) games: Vec<Game>,
    pub(super) found: bool,
    pub(super) state: State,
    pub(super) game: Game,
    pub(super) stack: Frames,
    pub(super) comment_buf: Vec<String>,
}

impl Parser {
    pub(super) fn new() -> Parser {
        Parser {
            games: Vec::new(),
            found: false,
            state: State::Bom,
            game: Game::empty(),
            stack: Frames::new(),
            comment_buf: Vec::new(),
        }
    }

    pub(super) fn reset_game(&mut self) {
        self.found = false;
        self.state = State::Pre;
        self.game = Game::empty();
        self.stack.reset();
        self.comment_buf.clear();
    }

    pub(super) fn read_headers<'a>(&mut self, line: &'a str) -> Option<(&'a str, bool)> {
        let mut fresh_line = true;
        let mut line = line;
        if self.state == State::Bom {
            line = line.strip_prefix('\u{FEFF}').unwrap_or(line);
            self.state = State::Pre;
        }
        if self.state == State::Pre {
            if js::is_blank(line) || line.starts_with('%') {
                return None;
            }
            self.found = true;
            self.state = State::Headers;
        }
        if line.starts_with('%') {
            return None;
        }
        while let Some((name, raw, rest)) =
            match_header(line).filter(|header| header.2.len() < line.len())
        {
            let value = raw.replace("\\\"", "\"").replace("\\\\", "\\");
            self.game.set_header(name, value);
            line = rest;
            fresh_line = false;
        }
        if js::is_blank(line) {
            return None;
        }
        self.state = State::Moves;
        Some((line, fresh_line))
    }

    pub(super) fn handle_line(&mut self, line: &str) {
        let mut fresh_line = true;
        let mut line = line;
        loop {
            match self.state {
                State::Bom | State::Pre | State::Headers => {
                    let Some(moves) = self.read_headers(line) else {
                        return;
                    };
                    (line, fresh_line) = moves;
                }
                State::Moves => {
                    if fresh_line {
                        if line.starts_with('%') {
                            return;
                        }
                        if js::is_blank(line) {
                            return self.emit();
                        }
                    }
                    let Some(comment) = self.read_moves_until_comment(line) else {
                        return;
                    };
                    line = comment;
                    self.state = State::Comment;
                }
                State::Comment => match line.find('}') {
                    None => {
                        self.comment_buf.push(line.to_string());
                        return;
                    }
                    Some(close) => {
                        let before = close.checked_sub(1).and_then(|i| line.as_bytes().get(i));
                        let end = if before == Some(&b' ') {
                            close - 1
                        } else {
                            close
                        };
                        self.comment_buf.push(line[..end].to_string());
                        self.handle_comment();
                        line = &line[close..];
                        self.state = State::Moves;
                        fresh_line = false;
                    }
                },
            }
        }
    }

    pub(super) fn read_moves_until_comment<'a>(&mut self, line: &'a str) -> Option<&'a str> {
        for (start, end) in tokens(line) {
            let token = &line[start..end];
            match token {
                ";" => {
                    let rest = &line[end..];
                    let text = rest.strip_prefix(' ').unwrap_or(rest).trim_end();
                    if !text.is_empty() {
                        self.comment_buf.push(text.to_string());
                        self.handle_comment();
                    }
                    return None;
                }
                "!" => self.handle_nag(1),
                "?" => self.handle_nag(2),
                "!!" => self.handle_nag(3),
                "??" => self.handle_nag(4),
                "!?" => self.handle_nag(5),
                "?!" => self.handle_nag(6),
                _ if token.starts_with('$') => {
                    self.handle_nag(token[1..].parse().unwrap_or(0));
                }
                _ if GameResult::is_token(token) => {
                    if self.stack.at_root() && GameResult::parse(token).is_decided() {
                        self.game.set_header("Result", token.to_string());
                    }
                }
                "(" => {
                    let parent = self.stack.current().parent;
                    self.stack.push(Frame {
                        parent,
                        root: false,
                        node: None,
                        starting_comments: None,
                    });
                }
                ")" => {
                    self.stack.pop();
                }
                "{" => {
                    let open = end;
                    let begin = if line.as_bytes().get(open) == Some(&b' ') {
                        open + 1
                    } else {
                        open
                    };
                    return Some(&line[begin..]);
                }
                _ => self.handle_move(token),
            }
        }
        None
    }

    pub(super) fn handle_move(&mut self, token: &str) {
        let san = if token.starts_with(['O', '0', 'o']) {
            San::new(&token.replace(['0', 'o'], "O").replace(['–', '—'], "-"))
        } else if matches!(token, "Z0" | "0000" | "@@@@") {
            San::new("--")
        } else {
            San::new(token)
        };
        let frame = self.stack.current_mut();
        if let Some(node) = frame.node {
            frame.parent = node;
        }
        let index = self.game.nodes.len();
        self.game.nodes.push(PgnNode {
            san,
            starting_comments: frame.starting_comments.take(),
            ..PgnNode::default()
        });
        frame.node = Some(index);
        frame.root = false;
        let parent = frame.parent;
        self.game.append_child(parent, index);
    }

    pub(super) fn handle_nag(&mut self, nag: u32) {
        if let Some(node) = self.stack.current().node {
            self.game
                .node_mut(node)
                .nags
                .get_or_insert_with(Vec::new)
                .push(nag);
        }
    }

    pub(super) fn handle_comment(&mut self) {
        let comment = self.comment_buf.join("\n");
        self.comment_buf.clear();
        let frame = self.stack.current_mut();
        if let Some(node) = frame.node {
            self.game
                .node_mut(node)
                .comments
                .get_or_insert_with(Vec::new)
                .push(comment);
        } else if frame.root {
            self.game
                .comments
                .get_or_insert_with(Vec::new)
                .push(comment);
        } else {
            frame
                .starting_comments
                .get_or_insert_with(Vec::new)
                .push(comment);
        }
    }

    pub(super) fn emit(&mut self) {
        if self.state == State::Comment {
            self.handle_comment();
        }
        if self.found {
            let game = std::mem::replace(&mut self.game, Game::empty());
            self.games.push(game);
        }
        self.reset_game();
    }
}
