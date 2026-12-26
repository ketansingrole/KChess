use std::path::{Path, PathBuf};
use std::sync::Arc;

use kchess_contracts::CoreError;
use kchess_contracts::check::{Username, check};
use kchess_contracts::types::{
    GamePageQuery, InsightsQuery, InsightsQueryFields, InsightsReport, Settings,
};
use kchess_core_base::host::{Config, Host};
use kchess_core_store::store::{Database, StoreContext, games, import, insights};
use rusqlite::Connection;
use rusqlite::types::ValueRef;
use serde::Serialize;
use serde_json::{Map, Value, json};
use tempfile::TempDir;

use crate::host::Recording;

pub const ENCRYPTED_PREFIX: &str = "enc:";

const OCTOBER_1_2026_UTC_MILLIS: i64 = 1_790_812_800_000;

#[derive(Clone, Copy, Debug)]
pub struct Secrets {
    pub available: bool,
    pub decrypts: bool,
}

impl Secrets {
    pub const ON: Secrets = Secrets {
        available: true,
        decrypts: true,
    };
    pub const OFF: Secrets = Secrets {
        available: false,
        decrypts: false,
    };
}

pub struct Store {
    dir: TempDir,
    legacy: Option<PathBuf>,
    pub host: Arc<Recording>,
    pub db: Arc<Database>,
    pub secrets: Secrets,
    migrated: std::sync::Mutex<bool>,
}

pub fn profile() -> Store {
    Store::new(None, Secrets::ON)
}

impl Store {
    pub fn new(legacy: Option<PathBuf>, secrets: Secrets) -> Store {
        let dir = tempfile::tempdir().expect("temporary profile");
        Store::in_dir(dir, legacy, secrets)
    }

    pub fn in_dir(dir: TempDir, legacy: Option<PathBuf>, secrets: Secrets) -> Store {
        let host = Arc::new(Recording::default());
        let db = Arc::new(Database::new(
            config(dir.path(), legacy.clone()),
            host.clone(),
        ));
        Store {
            dir,
            legacy,
            host,
            db,
            secrets,
            migrated: std::sync::Mutex::new(false),
        }
    }

    pub fn path(&self) -> &Path {
        self.dir.path()
    }

    pub fn close(&self) {
        self.db.close();
    }

    pub fn reopen_with(self, secrets: Secrets) -> Store {
        let Store { dir, legacy, .. } = self;
        Store::in_dir(dir, legacy, secrets)
    }

    pub fn read<T: Serialize>(
        &self,
        work: impl FnOnce(&StoreContext) -> Result<T, CoreError>,
    ) -> Result<Value, CoreError> {
        self.migrate();
        self.db.read(work).and_then(games::as_json)
    }

    pub fn write<T: Serialize>(
        &self,
        work: impl FnOnce(&StoreContext) -> Result<T, CoreError>,
    ) -> Result<Value, CoreError> {
        self.migrate();
        self.db.write(work).and_then(games::as_json)
    }

    fn migrate(&self) {
        let mut migrated = self
            .migrated
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !*migrated {
            *migrated = self.db.write(import::migrate).is_ok() && self.seal_legacy_logins().is_ok();
        }
    }

    fn seal_legacy_logins(&self) -> Result<(), CoreError> {
        let sealer = FixtureSealer(self.secrets);
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                        .expect("a runtime for the store's migration")
                        .block_on(import::seal_legacy_logins(&self.db, &sealer))
                })
                .join()
                .expect("the store's migration")
        })
    }

    pub fn save_login(
        &self,
        username: &str,
        token: &str,
        still_current: bool,
    ) -> Result<Value, String> {
        if !self.secrets.available {
            return Err("OS credential encryption is unavailable.".to_string());
        }
        let name = username.trim();
        check_username(name).map_err(|cause| cause.english())?;
        self.migrate();
        if !still_current {
            return Err("Login was cancelled by logout.".to_string());
        }
        let sealed = encrypt(token);
        self.write(|c| games::save_login(c.db, name, &sealed))
            .map_err(|cause| cause.message)
    }

    pub fn token(&self, username: &str) -> Option<String> {
        self.migrate();
        let encrypted = self
            .db
            .read(|c| games::token_ciphertext(c.db, username))
            .ok()??;
        if !self.secrets.available || !self.secrets.decrypts {
            return None;
        }
        encrypted.strip_prefix(ENCRYPTED_PREFIX).map(str::to_string)
    }

    pub fn rows(&self, sql: &str) -> Vec<Value> {
        let connection = self.connection();
        let mut statement = connection.prepare(sql).expect("query compiles");
        let names: Vec<String> = statement.column_names().map(str::to_string).collect();
        let mut rows = statement.query([]).expect("query runs");
        let mut out = Vec::new();
        while let Some(row) = rows.next().expect("row") {
            let mut object = Map::new();
            for (index, name) in names.iter().enumerate() {
                let value = match row.get_ref(index).expect("column") {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(number) => json!(number),
                    ValueRef::Real(number) => json!(number),
                    ValueRef::Text(text) => json!(String::from_utf8_lossy(text)),
                    ValueRef::Blob(_) => Value::Null,
                };
                object.insert(name.clone(), value);
            }
            out.push(Value::Object(object));
        }
        out
    }

    pub fn exec(&self, sql: &str) {
        self.connection()
            .execute_batch(sql)
            .unwrap_or_else(|cause| panic!("seeding failed: {cause}"));
    }

    fn connection(&self) -> Connection {
        self.create_schema_through_core();
        Connection::open(self.dir.path().join("kchess.db")).expect("the database file opens")
    }

    fn create_schema_through_core(&self) {
        self.db.read(|_| Ok(())).expect("the database opens");
    }
}

pub fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).expect("an array")
}

pub fn parse_settings(value: Value) -> Result<Settings, CoreError> {
    check::<Settings>(value).map_err(CoreError::new)
}

fn config(dir: &Path, legacy: Option<PathBuf>) -> Config {
    let mut config = Config::new(dir.to_path_buf());
    config.legacy_database_path = legacy;
    config
}

struct FixtureSealer(Secrets);

impl import::LoginSealer for FixtureSealer {
    async fn available(&self) -> Result<bool, CoreError> {
        Ok(self.0.available)
    }

    async fn seal(&self, token: &str) -> Result<String, CoreError> {
        Ok(encrypt(token))
    }
}

pub fn encrypt(plain: &str) -> String {
    format!("{ENCRYPTED_PREFIX}{plain}")
}

pub fn check_username(name: &str) -> Result<(), kchess_contracts::said::Said> {
    check::<Username>(Value::String(name.into())).map(|_| ())
}

pub fn check_page_query(query: &Value) -> Result<GamePageQuery, kchess_contracts::said::Said> {
    check::<GamePageQuery>(query.clone())
}

pub fn insights_query(query: &Value) -> InsightsQuery {
    check::<InsightsQuery>(query.clone()).expect("an insights query")
}

pub fn game_page(c: &StoreContext, query: &Value) -> Result<Value, CoreError> {
    let query = check_page_query(query).map_err(CoreError::new)?;
    Ok(serde_json::to_value(games::game_page(c, &query)?).expect("a page"))
}

pub fn game(id: &str, overrides: &[(&str, Value)]) -> Value {
    let mut game = json!({
        "id": id,
        "account": "Alice",
        "createdAt": 1_000,
        "lastMoveAt": 1_000,
        "rated": true,
        "speed": "blitz",
        "perf": "blitz",
        "status": "mate",
        "winner": "white",
        "color": "white",
        "opponent": "Bob",
        "opponentRating": 1500,
        "playerRating": 1520,
        "ratingDiff": 12,
        "moves": "e2e4 e7e5",
    });
    apply_overrides(
        game.as_object_mut().expect("a game is an object"),
        overrides,
    );
    game
}

pub fn library_game(id: &str, overrides: &[(&str, Value)]) -> Value {
    let mut game = game(id, &[]);
    let object = game.as_object_mut().expect("a game is an object");
    object.remove("opponentRating");
    let base = json!({
        "createdAt": OCTOBER_1_2026_UTC_MILLIS,
        "lastMoveAt": OCTOBER_1_2026_UTC_MILLIS,
        "playerRating": 1500,
        "ratingDiff": 8,
        "moves": "e4 e5",
        "pgn": "1. e4 e5 *",
    });
    for (key, value) in base.as_object().expect("base fields") {
        object.insert(key.clone(), value.clone());
    }
    apply_overrides(object, overrides);
    game
}

fn apply_overrides(object: &mut Map<String, Value>, overrides: &[(&str, Value)]) {
    for (key, value) in overrides {
        if value.is_null() {
            object.remove(*key);
        } else {
            object.insert((*key).to_string(), value.clone());
        }
    }
}

pub fn canonical(value: &Value) -> Value {
    match value {
        Value::Number(number) => match number.as_f64() {
            Some(float) if float.fract() == 0.0 && number.is_f64() => json!(float as i64),
            _ => value.clone(),
        },
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, inner)| (key.clone(), canonical(inner)))
                .collect(),
        ),
        _ => value.clone(),
    }
}

pub fn whole_insights(
    host: &dyn Host,
    db: &Connection,
    query: &InsightsQueryFields,
    now: f64,
) -> Result<InsightsReport, CoreError> {
    let mut report = insights::counted(host, db, query, now)?;
    (report.time_use, report.tactics) = insights::trend_rows(db, query, now)?.reports(host);
    Ok(report)
}
