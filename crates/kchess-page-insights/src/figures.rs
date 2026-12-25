use super::*;
use kchess_ui::text;

pub(crate) fn record(record: &GameRecord) -> (f64, f64, f64) {
    (record.win as f64, record.draw as f64, record.loss as f64)
}

pub(crate) fn by_time(hours: &[GameRecord]) -> Vec<(String, (f64, f64, f64))> {
    (0..24)
        .step_by(4)
        .map(|start| {
            let mut sum = (0., 0., 0.);
            for hour in hours.iter().skip(start).take(4) {
                let (win, draw, loss) = record(hour);
                sum = (sum.0 + win, sum.1 + draw, sum.2 + loss);
            }
            let hour = |hour: i8| kchess_ui::dates::hour_of_day(hour);
            (
                format!("{}–{}", hour(start as i8), hour(start as i8 + 4)),
                sum,
            )
        })
        .collect()
}

pub(crate) fn best_and_weakest(openings: &[OpeningRecord]) -> Option<(String, String)> {
    let score = |entry: &OpeningRecord| {
        let (win, draw, _) = record(&entry.record);
        (win + draw / 2.) / entry.record.total as f64
    };
    let mut enough: Vec<&OpeningRecord> = openings
        .iter()
        .filter(|entry| entry.record.total >= 5)
        .collect();
    enough.sort_by(|a, b| score(b).total_cmp(&score(a)));
    let (top, bottom) = (enough.first()?, enough.last()?);
    (!std::ptr::eq(*top, *bottom)).then(|| (top.name.clone(), bottom.name.clone()))
}

pub(crate) fn by_clock(time: Option<&TimeUseReport>) -> Vec<(String, (f64, f64, f64))> {
    let Some(time) = time else {
        return Vec::new();
    };
    [
        (text::insights::SHORT_OF_TIME, time.trouble),
        (text::insights::TIME_TO_SPARE, time.spare),
    ]
    .into_iter()
    .filter(|(_, part)| part.total > 0)
    .map(|(label, part)| (label.to_string(), record(&part)))
    .collect()
}

pub(crate) fn seconds(value: f64) -> String {
    if value < 60. {
        format!("{} s", kchess_ui::locale::decimal(value, 1))
    } else {
        let whole = value.round() as i64;
        text::insights::min_s(whole / 60, whole % 60)
    }
}

pub(crate) fn spare_line(rate: f64) -> String {
    text::insights::with_time_to_spare(kchess_ui::locale::decimal(rate, 1))
}

pub(crate) fn blunder_rate(entry: &Blunders) -> Option<f64> {
    (entry.moves > 0).then_some(100. * entry.blunders as f64 / entry.moves as f64)
}

pub(crate) fn balance(heights: &[f32], columns: usize) -> Vec<usize> {
    let fits = |limit: f32| {
        let mut used = 1;
        let mut height = 0.;
        let mut starts = vec![0];
        for (index, section) in heights.iter().enumerate() {
            if height > 0. && height + section > limit {
                used += 1;
                height = 0.;
                starts.push(index);
            }
            height += section;
        }
        (used <= columns).then_some(starts)
    };
    let mut limits: Vec<f32> = (0..heights.len())
        .flat_map(|start| {
            (start + 1..=heights.len()).map(move |end| heights[start..end].iter().sum())
        })
        .collect();
    limits.sort_by(f32::total_cmp);
    limits.into_iter().find_map(fits).unwrap_or_else(|| vec![0])
}

pub(crate) type Rows = Vec<(String, (f64, f64, f64))>;

pub(crate) fn columns(width: Pixels) -> usize {
    ((f32::from(width) + 16.) / 316.).floor().clamp(1., 3.) as usize
}

pub(crate) fn result_parts(report: &InsightsReport) -> Vec<(text::Message, Rows)> {
    let bands = |bands: &[kchess_contracts::types::BandRecord]| -> Rows {
        bands
            .iter()
            .map(|band| (text::said(&band.label), record(&band.record)))
            .collect()
    };
    vec![
        (
            text::insights::BY_COLOUR,
            vec![
                (text::SIDE_WHITE.into(), record(&report.by_color.white)),
                (text::SIDE_BLACK.into(), record(&report.by_color.black)),
            ],
        ),
        (
            text::insights::BY_SPEED,
            report
                .by_speed
                .iter()
                .map(|entry| {
                    let name = text::speed_text(entry.speed.label());
                    (name.to_string(), record(&entry.record))
                })
                .collect(),
        ),
        (
            text::insights::BY_OPPONENT_RATING,
            bands(&report.by_opponent),
        ),
        (text::insights::BY_GAME_LENGTH, bands(&report.by_length)),
        (text::insights::BY_CLOCK, by_clock(report.time_use.as_ref())),
        (
            text::insights::BY_DAY,
            report
                .by_weekday
                .iter()
                .enumerate()
                .map(|(day, entry)| (kchess_ui::dates::weekday_from_sunday(day), record(entry)))
                .collect(),
        ),
        (text::insights::BY_TIME_OF_DAY, by_time(&report.by_hour)),
        (
            text::insights::HOW_GAMES_ENDED,
            report
                .endings
                .iter()
                .map(|entry| {
                    (
                        text::said(&kchess_domain::records::games::status_label(&entry.status)),
                        record(&entry.record),
                    )
                })
                .collect(),
        ),
    ]
}
