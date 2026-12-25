use rusqlite::Connection;

use crate::store::sql::Sql as _;
use kchess_contracts::error::Result;
use kchess_domain::result::GameResult;

const AT_ONCE: usize = 1024;

pub(crate) struct Played {
    pub id: i64,
    pub fen: Option<String>,
    pub moves: Vec<u8>,
    pub outcome: GameResult,
    pub rating: Option<u16>,
    pub date: u32,
}

pub(crate) fn each<T: Send>(
    db: &Connection,
    wanted: &str,
    work: impl Fn(&Played) -> T + Sync,
    mut take: impl FnMut(T) -> Result<()>,
) -> Result<()> {
    let workers = kchess_host::env::cores();
    let (send, games) = std::sync::mpsc::sync_channel::<Vec<Played>>(workers * 2);
    let games = std::sync::Mutex::new(games);
    let (answer, answers) = std::sync::mpsc::channel::<Vec<T>>();
    std::thread::scope(|scope| -> Result<()> {
        let (send, answer) = (send, answer);
        for _ in 0..workers {
            let (games, answer, work) = (&games, answer.clone(), &work);
            scope.spawn(move || {
                loop {
                    let next = crate::tasks::lock(games).recv();
                    let Ok(read) = next else {
                        break;
                    };
                    if answer.send(read.iter().map(work).collect()).is_err() {
                        break;
                    }
                }
            });
        }
        drop(answer);
        let mut select = db
            .prepare(&format!(
                "SELECT g.id, g.fen, g.moves, g.result, g.rating, g.date_key FROM games g WHERE {wanted}"
            ))
            .sql()?;
        let mut rows = select.query([]).sql()?;
        let mut read = Vec::with_capacity(AT_ONCE);
        while let Some(row) = rows.next().sql()? {
            let rating: Option<i64> = row.get(4).sql()?;
            read.push(Played {
                id: row.get(0).sql()?,
                fen: row.get(1).sql()?,
                moves: row.get(2).sql()?,
                outcome: GameResult::from_score(row.get(3).sql()?),
                rating: rating.and_then(|rating| u16::try_from(rating).ok()),
                date: u32::try_from(row.get::<_, i64>(5).sql()?).unwrap_or(0),
            });
            if read.len() == AT_ONCE {
                if send.send(std::mem::take(&mut read)).is_err() {
                    break;
                }
                answers.try_iter().flatten().try_for_each(&mut take)?;
            }
        }
        if !read.is_empty() {
            send.send(read).ok();
        }
        drop(send);
        answers.iter().flatten().try_for_each(&mut take)
    })
}
