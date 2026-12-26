use std::sync::Arc;

use kchess_core_base::host::Config;
use kchess_core_base::test_host::TestHost;
use kchess_core_chesscom::chesscom::Chesscom;
use kchess_core_store::store::Database;
use tokio_util::sync::CancellationToken;

use crate::fixtures::Fixture;

pub struct Profile {
    _dir: tempfile::TempDir,
    pub database: Arc<Database>,
    pub chesscom: Chesscom,
}

pub fn profile(fixture: &Fixture) -> Profile {
    let dir = tempfile::tempdir().unwrap();
    let host = Arc::new(TestHost::default());
    let database = Arc::new(Database::new(
        Config::new(dir.path().to_path_buf()),
        host.clone(),
    ));
    let chesscom = Chesscom::new(
        Arc::clone(&database),
        host,
        Some(fixture.base.clone()),
        CancellationToken::new(),
    )
    .unwrap();
    Profile {
        _dir: dir,
        database,
        chesscom,
    }
}
