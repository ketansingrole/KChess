use super::analysis_tree::{comment_parts, line_end};
use crate::js;
use crate::tree::TreeNode;

pub const MOST_POINTS: u32 = 10;
pub const HINTS: usize = 2;
const COMMAND: &str = "tqu";
const LANGUAGE: &str = "En";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub uci: String,
    pub feedback: String,
    pub points: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Question {
    pub text: String,
    pub hints: Vec<String>,
    pub answers: Vec<Answer>,
}

impl Question {
    pub fn answer(&self, uci: &str) -> Option<&Answer> {
        self.answers.iter().find(|answer| answer.uci == uci)
    }

    pub fn best(&self) -> Option<&Answer> {
        self.answers.iter().rev().max_by_key(|answer| answer.points)
    }

    #[must_use]
    pub fn with_answer(mut self, answer: Answer) -> Question {
        match self
            .answers
            .iter_mut()
            .find(|known| known.uci == answer.uci)
        {
            Some(known) => *known = answer,
            None => self.answers.push(answer),
        }
        self
    }

    pub fn without_answer(mut self, uci: &str) -> Option<Question> {
        self.answers.retain(|answer| answer.uci != uci);
        (!self.answers.is_empty()).then_some(self)
    }

    fn read(command: &str) -> Option<Question> {
        let fields = command
            .strip_prefix("[%")?
            .strip_suffix(']')?
            .strip_prefix(COMMAND)?
            .strip_prefix(js::is_space)?;
        let mut fields = fields_of(fields).into_iter();
        let _language = fields.next()?;
        let text = fields.next()?;
        let hints = [fields.next()?, fields.next()?]
            .into_iter()
            .filter(|hint| !hint.is_empty())
            .collect();
        let rest: Vec<String> = fields.collect();
        let answers: Vec<Answer> = rest
            .chunks(3)
            .filter_map(|answer| {
                let uci = answer.first()?;
                crate::rules::parse_uci(uci)?;
                Some(Answer {
                    uci: uci.clone(),
                    feedback: answer.get(1).cloned().unwrap_or_default(),
                    points: answer
                        .get(2)
                        .and_then(|points| points.parse().ok())
                        .unwrap_or(MOST_POINTS)
                        .min(MOST_POINTS),
                })
            })
            .collect();
        (!answers.is_empty()).then_some(Question {
            text,
            hints,
            answers,
        })
    }

    fn written(&self) -> String {
        let hint = |index: usize| self.hints.get(index).map_or("", String::as_str);
        let mut fields = [LANGUAGE, &self.text, hint(0), hint(1)]
            .map(quoted)
            .to_vec();
        for answer in &self.answers {
            fields.push(quoted(&answer.uci));
            fields.push(quoted(&answer.feedback));
            fields.push(answer.points.to_string());
        }
        format!("[%{COMMAND} {}]", fields.join(","))
    }
}

fn quoted(text: &str) -> String {
    let kept: String = text
        .chars()
        .map(|c| match c {
            '"' => '\'',
            '[' | '{' => '(',
            ']' | '}' => ')',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    format!("\"{}\"", kept.trim())
}

fn fields_of(list: &str) -> Vec<String> {
    let mut fields = vec![String::new()];
    let mut inside = false;
    for c in list.chars() {
        match c {
            '"' => inside = !inside,
            ',' if !inside => fields.push(String::new()),
            c => {
                if let Some(field) = fields.last_mut() {
                    field.push(c);
                }
            }
        }
    }
    fields
        .into_iter()
        .map(|field| field.trim().to_string())
        .collect()
}

pub fn question_in(comments: &[String]) -> Option<Question> {
    comments
        .iter()
        .flat_map(|comment| comment_parts(comment).1)
        .find_map(Question::read)
}

pub fn with_question(comment: &str, question: Option<&Question>) -> String {
    let (text, commands) = comment_parts(comment);
    let kept = commands
        .into_iter()
        .filter(|command| !command.starts_with(&format!("[%{COMMAND}")))
        .map(ToString::to_string)
        .chain(question.map(Question::written));
    std::iter::once(text.trim_matches(js::is_space).to_string())
        .chain(kept)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn playable_question(root: &TreeNode, node: &TreeNode) -> Option<Question> {
    let mut question = question_in(node.comments.as_deref()?)?;
    let position = crate::rules::setup_start(root.variant(), &node.fen)?;
    question
        .answers
        .retain(|answer| crate::position::play_uci(&position, &answer.uci).is_some());
    (!question.answers.is_empty()).then_some(question)
}

pub fn has_questions(root: &TreeNode) -> bool {
    let mut waiting = vec![root];
    while let Some(node) = waiting.pop() {
        if playable_question(root, node).is_some() {
            return true;
        }
        waiting.extend(&node.children);
    }
    false
}

pub fn questions(root: &TreeNode) -> Vec<(String, Question)> {
    let mut found = Vec::new();
    let mut waiting = vec![(String::new(), root)];
    while let Some((path, node)) = waiting.pop() {
        waiting.extend(
            node.children
                .iter()
                .rev()
                .map(|child| (line_end(&path, std::slice::from_ref(&child.uci)), child)),
        );
        found.extend(playable_question(root, node).map(|question| (path, question)));
    }
    found
}

pub fn earned(points: u32, helped: u32) -> u32 {
    points.checked_shr(helped).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question() -> Question {
        Question {
            text: "Which piece is \"loose\", and how do you win it?".into(),
            hints: vec!["Look at b7]".into()],
            answers: vec![Answer {
                uci: "d1b3".into(),
                feedback: "Yes, it forks b7 and f7".into(),
                points: 5,
            }],
        }
    }

    #[test]
    fn a_question_is_kept_in_the_comment_beside_its_text() {
        let comment = with_question("Careful [%cal Gd1b3]", Some(&question()));
        assert_eq!(
            comment,
            "Careful [%cal Gd1b3] [%tqu \"En\",\"Which piece is 'loose', and how do you win it?\",\
             \"Look at b7)\",\"\",\"d1b3\",\"Yes, it forks b7 and f7\",5]"
        );
        let read = question_in(std::slice::from_ref(&comment)).expect("a question");
        assert_eq!(read.hints, ["Look at b7)"]);
        assert_eq!(read.answers, question().answers);
        assert_eq!(
            super::super::analysis_tree::comment_text(&comment),
            "Careful"
        );
        assert_eq!(with_question(&comment, None), "Careful [%cal Gd1b3]");
    }

    #[test]
    fn a_question_another_program_wrote_is_read() {
        let comment = r#"[%tqu "En","Find the winning move","","","h5h7","",10,"h5g6","slower",4]"#;
        let read = question_in(&[comment.to_string()]).expect("a question");
        assert_eq!(read.answers.len(), 2);
        assert_eq!(read.best().map(|answer| answer.uci.as_str()), Some("h5h7"));
        assert_eq!(read.answer("h5g6").map(|answer| answer.points), Some(4));
        assert_eq!(read.hints, Vec::<String>::new());
        assert_eq!(question_in(&["[%tqu \"En\",\"No move\"]".into()]), None);
    }

    #[test]
    fn questions_come_in_the_order_of_play_and_only_with_a_legal_answer() {
        let mut root = TreeNode::from_pgn("1. e4 (1. d4 d5) e5 2. Nf3 *").expect("a game");
        let ask = |uci: &str| {
            let answer = Answer {
                uci: uci.into(),
                feedback: String::new(),
                points: 10,
            };
            let asked = Question::default().with_answer(answer);
            Some(vec![with_question("", Some(&asked))])
        };
        root.node_at_mut("d2d4").comments = ask("d7d5");
        root.node_at_mut("e2e4 e7e5").comments = ask("g1f3");
        root.node_at_mut("e2e4").comments = ask("a1a5");
        assert!(has_questions(&root));
        let paths: Vec<String> = questions(&root).into_iter().map(|(path, _)| path).collect();
        assert_eq!(paths, ["e2e4 e7e5", "d2d4"]);

        root.node_at_mut("d2d4").comments = None;
        root.node_at_mut("e2e4 e7e5").comments = None;
        assert!(!has_questions(&root), "no answer can be played");
    }

    #[test]
    fn each_hint_or_wrong_move_halves_the_points() {
        assert_eq!(
            [0, 1, 2, 3, 40].map(|helped| earned(10, helped)),
            [10, 5, 2, 1, 0]
        );
    }

    #[test]
    fn an_answer_is_added_replaced_and_taken_off() {
        let second = Answer {
            uci: "e2e4".into(),
            feedback: String::new(),
            points: 3,
        };
        let both = question().with_answer(second.clone());
        assert_eq!(both.answers.len(), 2);
        let better = both.clone().with_answer(Answer {
            points: 9,
            ..second
        });
        assert_eq!(better.best().map(|answer| answer.points), Some(9));
        let one = better.without_answer("d1b3").expect("one left");
        assert_eq!(one.without_answer("e2e4"), None);
    }
}
