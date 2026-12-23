use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::{Connection, OptionalExtension as _, params};

use super::deep::{self, DeepBuilder};
use super::interest;
use super::schema;
use super::tree::{Stats, TreeBuilder};
use crate::store::sql::{Sql as _, batched, transaction};
use kchess_contracts::check::PgnPacking;
use kchess_contracts::error::{CoreError, Result};
use kchess_contracts::types::DatabaseSource;
use kchess_domain::gamedb::{self, Stored};
use kchess_domain::pgn::{PgnItem, PgnReader};
use kchess_domain::result::GameResult;

const GAMES_PER_COMMIT: u64 = 5_000;

const NAME_CACHE_BYTES: usize = 32 << 20;
const CACHED_NAME_OVERHEAD: usize = 97;

pub(crate) enum Target {
    New {
        file: PathBuf,
        partial: PathBuf,
        name: String,
        source: DatabaseSource,
        attribution: Option<String>,
    },
    Existing {
        file: PathBuf,
    },
    Replace {
        file: PathBuf,
    },
    Swap {
        file: PathBuf,
        old: i64,
    },
}

pub(crate) struct Input<R> {
    pub reader: R,
    pub total_bytes: u64,
    pub packing: PgnPacking,
    pub label: Option<String>,
    pub keep: Option<Keep>,
    pub entry: Option<Entry>,
}

pub(crate) type Entry = fn(&str) -> bool;

pub(crate) type Keep = Box<dyn FnMut(&[u8]) -> bool + Send>;

const MAX_HEADERS: usize = 64 * 1024;

pub(crate) struct HeaderFilter<R> {
    inner: R,
    keep: Keep,
    line: Vec<u8>,
    headers: Vec<u8>,
    out: Vec<u8>,
    at: usize,
    state: Filtering,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filtering {
    Headers,
    Moves { kept: bool },
}

impl<R: io::BufRead> HeaderFilter<R> {
    pub(crate) fn new(inner: R, keep: Keep) -> HeaderFilter<R> {
        HeaderFilter {
            inner,
            keep,
            line: Vec::new(),
            headers: Vec::new(),
            out: Vec::new(),
            at: 0,
            state: Filtering::Moves { kept: false },
        }
    }

    fn decide(&mut self) -> bool {
        let kept = self.headers.len() <= MAX_HEADERS && (self.keep)(&self.headers);
        if kept {
            self.out.extend_from_slice(&self.headers);
        }
        self.headers.clear();
        kept
    }

    fn fill(&mut self) -> io::Result<()> {
        self.out.clear();
        self.at = 0;
        while self.out.len() < 64 * 1024 {
            self.line.clear();
            if self.inner.read_until(b'\n', &mut self.line)? == 0 {
                if self.state == Filtering::Headers {
                    self.decide();
                    self.state = Filtering::Moves { kept: false };
                }
                break;
            }
            let header = self.line.first() == Some(&b'[');
            match self.state {
                Filtering::Headers if header => {
                    if self.headers.len() <= MAX_HEADERS {
                        self.headers.extend_from_slice(&self.line);
                    }
                }
                Filtering::Headers => {
                    let kept = self.decide();
                    if kept {
                        self.out.extend_from_slice(&self.line);
                    }
                    self.state = Filtering::Moves { kept };
                }
                Filtering::Moves { .. } if header => {
                    self.state = Filtering::Headers;
                    self.headers.extend_from_slice(&self.line);
                }
                Filtering::Moves { kept } => {
                    if kept {
                        self.out.extend_from_slice(&self.line);
                    }
                }
            }
        }
        Ok(())
    }
}

impl<R: io::BufRead> Read for HeaderFilter<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.at == self.out.len() {
            self.fill()?;
        }
        let n = buf.len().min(self.out.len() - self.at);
        buf[..n].copy_from_slice(&self.out[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

fn kept(input: impl io::BufRead + 'static, keep: Option<Keep>) -> Box<dyn io::BufRead> {
    match keep {
        Some(keep) => Box::new(BufReader::with_capacity(
            1 << 20,
            HeaderFilter::new(input, keep),
        )),
        None => Box::new(input),
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Count {
    pub games: u64,
    pub skipped: u64,
    pub bytes: u64,
    pub total_bytes: u64,
}

pub(crate) trait Watch {
    fn reading(&mut self, count: Count);
    fn indexing(&mut self, count: Count);
    fn cancelled(&self) -> bool;
}

struct Counted<R> {
    inner: R,
    read: Arc<AtomicU64>,
}

impl<R: Read> Read for Counted<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(out)?;
        self.read.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

impl<R: Seek> Seek for Counted<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = self.inner.seek(to)?;
        self.read.store(at, Ordering::Relaxed);
        Ok(at)
    }
}

pub(crate) fn archived_pgn(name: &str) -> bool {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    name.to_ascii_lowercase().ends_with(".pgn")
        && !name.starts_with("__MACOSX/")
        && !base.starts_with("._")
}

fn unzip_pgn(
    reader: impl Read + Seek,
    wanted: Entry,
    mut sink: impl FnMut(&[u8]) -> io::Result<()>,
) -> Result<()> {
    let unreadable = |cause: zip::result::ZipError| {
        if let zip::result::ZipError::UnsupportedArchive(why) = cause
            && why == zip::result::ZipError::PASSWORD_REQUIRED
        {
            return CoreError::new(kchess_contracts::said::THAT_ZIP_IS_PASSWORD_PROTECTED);
        }
        CoreError::caused_by(kchess_contracts::said::THAT_ZIP_COULD_NOT_BE_READ, cause)
    };
    let stopped = |cause: io::Error| {
        CoreError::caused_by(kchess_contracts::said::THAT_ZIP_COULD_NOT_BE_READ, cause)
    };
    let mut archive = zip::ZipArchive::new(reader).map_err(unreadable)?;
    let mut found = false;
    let mut chunk = vec![0u8; 64 * 1024];
    for index in 0..archive.len() {
        let mut entry = {
            let about = archive.by_index_data(index).map_err(unreadable)?;
            let name = about.name().map_err(unreadable)?;
            if about.is_dir() || !wanted(&name) {
                continue;
            }
            archive.by_index(index).map_err(unreadable)?
        };
        found = true;
        loop {
            let n = entry.read(&mut chunk).map_err(stopped)?;
            if n == 0 {
                break;
            }
            sink(&chunk[..n]).map_err(stopped)?;
        }
        sink(b"\n\n").map_err(stopped)?;
    }
    if !found {
        return Err(CoreError::new(
            kchess_contracts::said::THAT_ZIP_HOLDS_NO_PGN_FILE,
        ));
    }
    Ok(())
}

const SEVEN_ZIP_MEMORY_KB: usize = 2 * 1024 * 1024;

fn un7z_pgn(
    reader: impl Read + Seek,
    wanted_name: Entry,
    mut sink: impl FnMut(&[u8]) -> io::Result<()>,
) -> Result<()> {
    use sevenz_rust2::{ArchiveReader, Error, Password};
    let locked = || CoreError::new(kchess_contracts::said::THAT_7Z_IS_PASSWORD_PROTECTED);
    let unreadable = |cause: Error| match cause {
        Error::PasswordRequired | Error::MaybeBadPassword(_) => locked(),
        Error::UnsupportedCompressionMethod(method) if method.contains("AES") => locked(),
        Error::UnsupportedCompressionMethod(_) => {
            CoreError::new(kchess_contracts::said::THAT_7Z_USES_A_COMPRESSION_KCHESS_CANT)
        }
        Error::MaxMemLimited { .. } => {
            CoreError::new(kchess_contracts::said::THAT_7Z_NEEDS_MORE_MEMORY_THAN_KCHESS)
        }
        cause => CoreError::caused_by(kchess_contracts::said::THAT_7Z_COULD_NOT_BE_READ, cause),
    };
    let mut archive =
        ArchiveReader::new_with_memory_limit(reader, Password::empty(), SEVEN_ZIP_MEMORY_KB)
            .map_err(unreadable)?;
    archive.set_thread_count(1);
    let wanted = |entry: &sevenz_rust2::ArchiveEntry| {
        entry.has_stream()
            && !entry.is_directory()
            && !entry.is_anti_item
            && wanted_name(entry.name())
    };
    let about = archive.archive();
    let pgn: Vec<usize> = (about.files.iter().enumerate())
        .filter(|(_, entry)| wanted(entry))
        .map(|(index, _)| index)
        .collect();
    if pgn.is_empty() {
        return Err(CoreError::new(
            kchess_contracts::said::THAT_7Z_HOLDS_NO_PGN_FILE,
        ));
    }
    if pgn.iter().any(|&index| about.is_file_encrypted(index)) {
        return Err(locked());
    }
    let mut chunk = vec![0u8; 64 * 1024];
    archive
        .for_each_entries(|entry, read| {
            if !wanted(entry) {
                return Ok(true);
            }
            loop {
                let n = read.read(&mut chunk)?;
                if n == 0 {
                    break;
                }
                sink(&chunk[..n])?;
            }
            sink(b"\n\n")?;
            Ok(true)
        })
        .map_err(unreadable)
}

fn bunzip_pgn(reader: impl Read, mut sink: impl FnMut(&[u8]) -> io::Result<()>) -> Result<()> {
    let unreadable = |cause| {
        CoreError::caused_by(
            kchess_contracts::said::THAT_FILE_IS_NOT_A_READABLE_PGN,
            cause,
        )
    };
    let mut decoder = bzip2::read::MultiBzDecoder::new(BufReader::new(reader));
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        let n = decoder.read(&mut chunk).map_err(unreadable)?;
        if n == 0 {
            return Ok(());
        }
        sink(&chunk[..n]).map_err(unreadable)?;
    }
}

fn cancelled_error() -> CoreError {
    CoreError::new(kchess_contracts::said::IMPORT_CANCELLED)
}

pub(crate) struct Source {
    file: File,
    name: Option<String>,
    entry: Option<Entry>,
}

impl Source {
    pub(crate) fn chosen(path: &Path, profile: &Path) -> Result<Source> {
        let unreadable =
            |e| CoreError::caused_by(kchess_contracts::said::COULD_NOT_READ_THAT_FILE, e);
        let real = std::fs::canonicalize(path).map_err(unreadable)?;
        if let Ok(profile) = std::fs::canonicalize(profile)
            && real.starts_with(&profile)
        {
            return Err(CoreError::new(
                kchess_contracts::said::CHOOSE_A_FILE_OUTSIDE_KCHESSS_OWN_FOLDER,
            ));
        }
        let file = File::open(&real).map_err(unreadable)?;
        if !file.metadata().map_err(unreadable)?.is_file() {
            return Err(CoreError::new(
                kchess_contracts::said::CHOOSE_A_PGN_PGN_ZST_PGN_BZ2,
            ));
        }
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned());
        Ok(Source {
            file,
            name,
            entry: None,
        })
    }

    pub(crate) fn downloaded(path: &Path, name: &str) -> Result<Source> {
        let file = File::open(path).map_err(|e| {
            CoreError::caused_by(kchess_contracts::said::COULD_NOT_READ_THE_DOWNLOAD, e)
        })?;
        Ok(Source {
            file,
            name: Some(name.to_string()),
            entry: None,
        })
    }

    pub(crate) fn only(self, entry: Entry) -> Source {
        Source {
            entry: Some(entry),
            ..self
        }
    }
}

struct Names {
    table: &'static str,
    words: &'static str,
    ids: HashMap<String, i64>,
    cached_bytes: usize,
}

impl Names {
    fn new(table: &'static str, words: &'static str) -> Names {
        Names {
            table,
            words,
            ids: HashMap::new(),
            cached_bytes: 0,
        }
    }

    fn cache(&mut self, name: &str, id: i64) {
        let cost = name.len() + CACHED_NAME_OVERHEAD;
        if self.cached_bytes + cost <= NAME_CACHE_BYTES {
            self.cached_bytes += cost;
            self.ids.insert(name.to_string(), id);
        }
    }

    fn id(&mut self, db: &Connection, name: &str) -> Result<i64> {
        if let Some(&id) = self.ids.get(name) {
            return Ok(id);
        }
        let (table, words) = (self.table, self.words);
        let folded = gamedb::fold_name(name);
        let added = db
            .prepare_cached(&format!(
                "INSERT INTO {table} (name, norm) VALUES (?1, ?2) ON CONFLICT (name) DO NOTHING"
            ))
            .sql()?
            .execute(params![name, folded])
            .sql()?;
        let id: i64 = db
            .prepare_cached(&format!("SELECT id FROM {table} WHERE name = ?1"))
            .sql()?
            .query_row([name], |row| row.get(0))
            .sql()?;
        if added > 0 {
            let mut add = db
                .prepare_cached(&format!(
                    "INSERT OR IGNORE INTO {words} (word, id) VALUES (?1, ?2)"
                ))
                .sql()?;
            for word in folded.split(' ').filter(|word| !word.is_empty()) {
                add.execute(params![word, id]).sql()?;
            }
        }
        self.cache(name, id);
        Ok(id)
    }
}

fn date_key(stored: &Stored) -> u32 {
    let day = stored
        .date
        .as_deref()
        .and_then(|date| date.split(['.', '-', '/']).nth(2))
        .and_then(|day| day.parse::<u32>().ok())
        .filter(|day| (1..=31).contains(day))
        .unwrap_or(0);
    let year = stored.year.and_then(|y| u32::try_from(y).ok()).unwrap_or(0);
    year * 10_000 + u32::from(stored.month.unwrap_or(0)) * 100 + day
}

fn low_elo(stored: &Stored) -> Option<u16> {
    Some(stored.white_elo?.min(stored.black_elo?))
}

fn rating(stored: &Stored) -> Option<u16> {
    match (stored.white_elo, stored.black_elo) {
        (Some(w), Some(b)) => Some(((u32::from(w) + u32::from(b)) / 2) as u16),
        (one, other) => one.or(other),
    }
}

fn insert_game(
    db: &Connection,
    import: i64,
    stored: &Stored,
    players: &mut Names,
    events: &mut Names,
) -> Result<i64> {
    let white = players.id(db, &stored.white)?;
    let black = players.id(db, &stored.black)?;
    let event = match &stored.event {
        Some(event) => Some(events.id(db, event)?),
        None => None,
    };
    db.prepare_cached(
        "INSERT INTO games (import_id, white, black, event, site, date, date_key, year, round,
            white_elo, black_elo, rating, low_elo, result, eco, opening, fen, plies, moves, extra)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18,
            ?19, ?20)",
    )
    .sql()?
    .execute(params![
        import,
        white,
        black,
        event,
        stored.site,
        stored.date,
        date_key(stored),
        stored.year,
        stored.round,
        stored.white_elo,
        stored.black_elo,
        rating(stored),
        low_elo(stored),
        stored.outcome.score(),
        stored.eco,
        stored.opening,
        stored.fen,
        stored.plies as i64,
        stored.moves,
        stored.extra,
    ])
    .sql()?;
    let id = db.last_insert_rowid();
    let score = interest::score(
        stored.fen.as_deref(),
        &stored.moves,
        stored.outcome,
        rating(stored),
    );
    interest::keep(db, id, score)?;
    Ok(id)
}

fn index_game(
    tree: &mut TreeBuilder,
    deep: &mut DeepBuilder,
    id: i64,
    stored: &Stored,
    depth: u32,
) -> Result<()> {
    let game = Indexed {
        id,
        outcome: stored.outcome,
        rating: rating(stored),
        date: date_key(stored),
        fen: stored.fen.as_deref(),
        moves: &stored.moves,
    };
    index_moves(tree, deep, &game, depth)
}

pub(crate) struct Indexed<'a> {
    pub id: i64,
    pub outcome: GameResult,
    pub rating: Option<u16>,
    pub date: u32,
    pub fen: Option<&'a str>,
    pub moves: &'a [u8],
}

pub(crate) fn index_moves(
    tree: &mut TreeBuilder,
    deep: &mut DeepBuilder,
    game: &Indexed<'_>,
    depth: u32,
) -> Result<()> {
    if game.outcome == GameResult::Unknown {
        return Ok(());
    }
    let Some(start) = gamedb::start_of(game.fen) else {
        return Ok(());
    };
    let id = game.id;
    let stats = Stats::of(id, game.outcome, game.rating, game.date);
    let mut ply = 0;
    let mut failed = None;
    let mut structure = None;
    gamedb::walk_line(&start, game.moves, |pos, m| {
        let added = if ply < depth {
            tree.add(gamedb::position_key(pos), gamedb::pack_move(m), &stats)
        } else {
            let key = gamedb::structure_key(pos);
            if structure == Some(key) {
                Ok(())
            } else {
                structure = Some(key);
                deep.add(key, id)
            }
        };
        ply += 1;
        match added {
            Ok(()) => true,
            Err(error) => {
                failed = Some(error);
                false
            }
        }
    });
    failed.map_or(Ok(()), Err)
}

pub(crate) fn run(
    source: Source,
    packing: PgnPacking,
    target: &Target,
    dir: &Path,
    capacity: usize,
    watch: &mut dyn Watch,
) -> Result<Count> {
    let Source {
        file,
        name: file_name,
        entry,
    } = source;
    let total_bytes = file.metadata().map(|m| m.len()).unwrap_or(0);
    let input = Input {
        reader: file,
        total_bytes,
        packing,
        label: file_name,
        keep: None,
        entry,
    };
    read_into(input, target, dir, capacity, watch)
}

pub(crate) fn read_into<R: Read + Seek + Send + 'static>(
    input: Input<R>,
    target: &Target,
    dir: &Path,
    capacity: usize,
    watch: &mut dyn Watch,
) -> Result<Count> {
    let Input {
        reader,
        total_bytes,
        packing,
        label,
        keep,
        entry,
    } = input;
    let wanted = entry.unwrap_or(archived_pgn);
    let read = Arc::new(AtomicU64::new(0));
    let counted = Counted {
        inner: reader,
        read: Arc::clone(&read),
    };
    let now = crate::time::now_ms();
    let (db, adding, replacing) = open_target(target, now)?;
    let result = (|| {
        let (depth, import) = begin_import(&db, label.as_deref(), now)?;
        let count = if packing != PgnPacking::Plain {
            let (receive, decoder) = start_decoder(counted, packing, wanted)?;
            let input = kept(
                BufReader::with_capacity(1 << 20, crate::zst::ChannelReader::new(receive)),
                keep,
            );
            let games = read_games(
                &db,
                import,
                input,
                depth,
                dir,
                capacity,
                &read,
                total_bytes,
                watch,
            );
            let decoded = decoder.join().map_err(|_| {
                CoreError::new(kchess_contracts::said::THE_IMPORT_STOPPED_TRY_AGAIN)
            })?;
            match (games, decoded) {
                (Ok(games), Ok(())) => Ok(games),
                (Err(error), _) | (Ok(_), Err(error)) => Err(error),
            }?
        } else {
            let input = kept(BufReader::with_capacity(1 << 20, counted), keep);
            read_games(
                &db,
                import,
                input,
                depth,
                dir,
                capacity,
                &read,
                total_bytes,
                watch,
            )?
        };
        Ok::<_, CoreError>((import, count))
    })();
    let (import, (count, tree, deep)) = match result {
        Ok(done) => done,
        Err(error) => return Err(undone(error, db, target)),
    };
    watch.indexing(count);
    let finished = if let Target::Swap { old, .. } = target {
        super::edit::swap(&db, dir, (import, count), *old, watch)
    } else {
        finish_import(&db, import, count, (tree, deep), (adding, replacing), watch)
    };
    if let Err(error) = finished {
        return Err(undone(error, db, target));
    }
    drop(db);
    if let Target::New { file, partial, .. } = target {
        std::fs::rename(partial, file).map_err(|e| {
            remove_files(partial);
            CoreError::caused_by(kchess_contracts::said::COULD_NOT_SAVE_THE_DATABASE, e)
        })?;
    }
    Ok(count)
}

fn open_target(target: &Target, now: i64) -> Result<(Connection, bool, bool)> {
    Ok(match target {
        Target::New {
            partial,
            name,
            source,
            attribution,
            ..
        } => {
            remove_files(partial);
            let db = schema::create(partial, name, *source, attribution.as_deref(), now)?;
            (db, false, false)
        }
        Target::Existing { file } => (schema::open_write(file)?, true, false),
        Target::Replace { file } => (schema::open_write(file)?, true, true),
        Target::Swap { file, .. } => (schema::open_write(file)?, true, false),
    })
}

fn begin_import(db: &Connection, label: Option<&str>, now: i64) -> Result<(u32, i64)> {
    let depth: u32 = db
        .query_row("SELECT index_depth FROM meta WHERE id = 1", [], |row| {
            row.get(0)
        })
        .sql()?;
    transaction(db, || {
        db.execute_batch(
            "DELETE FROM games WHERE import_id IN
               (SELECT id FROM imports WHERE finished_at IS NULL);
             DELETE FROM imports WHERE finished_at IS NULL;",
        )
        .sql()
    })?;
    db.execute(
        "INSERT INTO imports (started_at, file) VALUES (?1, ?2)",
        params![now, label],
    )
    .sql()?;
    Ok((depth, db.last_insert_rowid()))
}

type Decoder = (
    tokio::sync::mpsc::Receiver<Vec<u8>>,
    std::thread::JoinHandle<Result<()>>,
);

fn start_decoder<R: Read + Seek + Send + 'static>(
    counted: Counted<R>,
    packing: PgnPacking,
    wanted: Entry,
) -> Result<Decoder> {
    let (send, receive) = tokio::sync::mpsc::channel::<Vec<u8>>(16);
    let decoder = std::thread::Builder::new()
        .name("kchess-gamedb-decode".into())
        .spawn(move || {
            let sink = |chunk: &[u8]| {
                send.blocking_send(chunk.to_vec())
                    .map_err(|_| io::Error::other("import stopped"))
            };
            match packing {
                PgnPacking::Zip => unzip_pgn(counted, wanted, sink),
                PgnPacking::SevenZip => un7z_pgn(counted, wanted, sink),
                PgnPacking::Bzip2 => bunzip_pgn(counted, sink),
                _ => crate::zst::decode(counted, sink).map_err(|cause| {
                    CoreError::caused_by(
                        kchess_contracts::said::THAT_FILE_IS_NOT_A_READABLE_PGN_2,
                        cause,
                    )
                }),
            }
        })
        .map_err(|e| CoreError::caused_by(kchess_contracts::said::COULD_NOT_START_THE_IMPORT, e))?;
    Ok((receive, decoder))
}

pub(crate) fn mark_finished(db: &Connection, import: i64, count: Count) -> Result<()> {
    db.execute(
        "UPDATE imports SET finished_at = ?2, games = ?3, skipped = ?4 WHERE id = ?1",
        params![
            import,
            crate::time::now_ms(),
            count.games as i64,
            count.skipped as i64
        ],
    )
    .sql()?;
    Ok(())
}

fn finish_import(
    db: &Connection,
    import: i64,
    count: Count,
    (tree, deep): (TreeBuilder, DeepBuilder),
    (adding, replacing): (bool, bool),
    watch: &mut dyn Watch,
) -> Result<()> {
    if watch.cancelled() {
        return Err(cancelled_error());
    }
    let finish = || {
        if replacing {
            db.execute("DELETE FROM games WHERE import_id != ?1", [import])
                .sql()?;
            db.execute("DELETE FROM imports WHERE id != ?1", [import])
                .sql()?;
            db.execute_batch(
                "DELETE FROM tree;
                             DELETE FROM lone;
                             DELETE FROM deep;
                             DELETE FROM players WHERE id NOT IN
                               (SELECT white FROM games UNION SELECT black FROM games);
                             DELETE FROM player_words WHERE id NOT IN (SELECT id FROM players);
                             DELETE FROM events WHERE id NOT IN
                               (SELECT event FROM games WHERE event IS NOT NULL);
                             DELETE FROM event_words WHERE id NOT IN (SELECT id FROM events);
                             UPDATE meta SET deep_built = 1 WHERE id = 1;",
            )
            .sql()?;
        }
        tree.write(db, adding && !replacing, &|| watch.cancelled())?;
        deep.write(db, &|| watch.cancelled())?;
        mark_finished(db, import, count)?;
        db.execute(
            "UPDATE meta SET updated_at = ?1 WHERE id = 1",
            [crate::time::now_ms()],
        )
        .sql()?;
        Ok(())
    };
    if adding {
        transaction(db, finish)?;
    } else {
        finish()?;
        if watch.cancelled() {
            return Err(cancelled_error());
        }
        schema::finish(db)?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn read_games(
    db: &Connection,
    import: i64,
    input: impl std::io::BufRead,
    depth: u32,
    dir: &Path,
    capacity: usize,
    read: &AtomicU64,
    total_bytes: u64,
    watch: &mut dyn Watch,
) -> Result<(Count, TreeBuilder, DeepBuilder)> {
    let mut tree = TreeBuilder::new(dir, capacity)?;
    let mut deep = DeepBuilder::new(dir, deep::CAPACITY)?;
    let mut players = Names::new("players", "player_words");
    let mut events = Names::new("events", "event_words");
    let mut count = Count {
        total_bytes,
        ..Count::default()
    };
    batched(db, GAMES_PER_COMMIT, |batches| {
        for item in PgnReader::new(input) {
            let item = item.map_err(|e| {
                CoreError::caused_by(kchess_contracts::said::COULD_NOT_READ_THAT_FILE, e)
            })?;
            let stored = match item {
                PgnItem::Game(game) => gamedb::store(&game).ok(),
                PgnItem::TooLarge => None,
            };
            let Some(stored) = stored else {
                count.skipped += 1;
                continue;
            };
            batches.write(|| {
                let id = insert_game(db, import, &stored, &mut players, &mut events)?;
                index_game(&mut tree, &mut deep, id, &stored, depth)?;
                count.games += 1;
                if (count.games + count.skipped).is_multiple_of(1_000) {
                    if watch.cancelled() {
                        return Err(cancelled_error());
                    }
                    count.bytes = read.load(Ordering::Relaxed);
                    watch.reading(count);
                }
                Ok(())
            })?;
        }
        Ok(())
    })?;
    count.bytes = read.load(Ordering::Relaxed);
    watch.reading(count);
    Ok((count, tree, deep))
}

pub(crate) fn remove_files(file: &Path) {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let mut name = file.as_os_str().to_owned();
        name.push(suffix);
        std::fs::remove_file(PathBuf::from(name)).ok();
    }
}

fn undone(error: CoreError, db: Connection, target: &Target) -> CoreError {
    match undo(db, target) {
        Ok(()) => error,
        Err(failure) => error.with_failed_step("undoing the import", failure),
    }
}

fn undo(db: Connection, target: &Target) -> Result<()> {
    match target {
        Target::New { partial, .. } => {
            drop(db);
            remove_files(partial);
            Ok(())
        }
        Target::Existing { .. } | Target::Replace { .. } | Target::Swap { .. } => {
            let unfinished: Option<i64> = db
                .query_row(
                    "SELECT id FROM imports WHERE finished_at IS NULL ORDER BY id DESC LIMIT 1",
                    [],
                    |row| row.get(0),
                )
                .optional()
                .sql()?;
            let Some(import) = unfinished else {
                return Ok(());
            };
            transaction(&db, || {
                db.execute("DELETE FROM games WHERE import_id = ?1", [import])
                    .sql()?;
                db.execute("DELETE FROM imports WHERE id = ?1", [import])
                    .sql()?;
                Ok(())
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::OpenFlags;

    use super::*;

    #[test]
    fn the_name_cache_stops_growing_at_its_memory_budget() {
        let mut names = Names::new("players", "player_words");
        let name = "x".repeat(NAME_CACHE_BYTES / 2 - CACHED_NAME_OVERHEAD);
        names.cache(&name, 1);
        names.cache(&format!("{name}y"), 2);
        names.cache("z", 3);
        assert_eq!(names.ids.get(name.as_str()), Some(&1));
        assert_eq!(names.ids.get(format!("{name}y").as_str()), None);
        assert_eq!(names.ids.get("z"), Some(&3));
        assert!(names.cached_bytes <= NAME_CACHE_BYTES);
    }

    #[test]
    fn an_undo_that_fails_joins_the_imports_error() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("games.db");
        let db = schema::create(&file, "Games", DatabaseSource::Imported, None, 1).unwrap();
        db.execute(
            "INSERT INTO imports (started_at, file) VALUES (1, 'a.pgn')",
            [],
        )
        .unwrap();
        drop(db);
        let read_only =
            Connection::open_with_flags(&file, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let target = Target::Existing { file: file.clone() };
        let error = undone(
            CoreError::new(kchess_contracts::said::Said::data(
                "Could not import the games.",
            )),
            read_only,
            &target,
        );
        assert_eq!(error.message, "Could not import the games.");
        let detail = error.detail.unwrap_or_default();
        assert!(
            detail.starts_with("undoing the import failed: "),
            "{detail}"
        );

        let db = schema::open_write(&file).unwrap();
        let error = undone(
            CoreError::new(kchess_contracts::said::Said::data(
                "Could not import the games.",
            )),
            db,
            &target,
        );
        assert_eq!(error.detail, None);
        let left: i64 = Connection::open(&file)
            .unwrap()
            .query_row("SELECT count(*) FROM imports", [], |row| row.get(0))
            .unwrap();
        assert_eq!(left, 0);
    }
}
