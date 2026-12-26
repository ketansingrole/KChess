use shakmaty::Color;

use crate::library::{Drill, Study};
use crate::training::puzzle::Puzzle;
use crate::training::repetition::{Card, RepertoireSchedule};

pub struct Due<'a> {
    pub studies: &'a [Study],
    pub schedule: &'a RepertoireSchedule,
    pub mistakes: &'a [Drill],
    pub endgames: Vec<(&'a str, &'a Card)>,
    pub puzzles: Vec<(&'a Puzzle, &'a Card)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DueRepertoire {
    pub study: String,
    pub name: String,
    pub color: Color,
    pub due: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Today {
    pub repertoires: Vec<DueRepertoire>,
    pub mistakes: usize,
    pub endgames: usize,
    pub puzzles: Vec<Puzzle>,
}

impl Today {
    pub fn at(due: &Due<'_>, now: f64) -> Today {
        let mut repertoires: Vec<DueRepertoire> = due
            .schedule
            .0
            .iter()
            .filter_map(|(key, table)| {
                let (study, color) = key.rsplit_once(':')?;
                let color = crate::color::from_name(color)?;
                let study = due.studies.iter().find(|saved| saved.id == study)?;
                let count = crate::training::repertoire_lines::due_in_study(study, table, now);
                (count > 0).then(|| DueRepertoire {
                    study: study.id.clone(),
                    name: study.name.clone(),
                    color,
                    due: count,
                })
            })
            .collect();
        repertoires.sort_by_key(|repertoire| std::cmp::Reverse(repertoire.due));
        let drills = &crate::training::data::data().endgame_drills;
        Today {
            repertoires,
            mistakes: due
                .mistakes
                .iter()
                .filter(|drill| drill.due_at_ms() <= now)
                .count(),
            endgames: due
                .endgames
                .iter()
                .filter(|(_, card)| card.is_due(now))
                .filter(|(drill, _)| {
                    drill.starts_with("own:") || drills.iter().any(|known| known.id == *drill)
                })
                .count(),
            puzzles: due
                .puzzles
                .iter()
                .filter(|(_, card)| card.is_due(now))
                .map(|(puzzle, _)| (*puzzle).clone())
                .collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.repertoires.is_empty()
            && self.mistakes == 0
            && self.endgames == 0
            && self.puzzles.is_empty()
    }
}
