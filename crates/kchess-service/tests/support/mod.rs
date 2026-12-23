use std::path::{Path, PathBuf};
use std::time::Duration;

const STARTING_WITHIN: Duration = Duration::from_secs(30);
const ENDING_WITHIN: Duration = Duration::from_secs(10);

pub fn service_in(folder: &Path) -> PathBuf {
    kchess_testkit::build::own_copy("kchess-service", "kchess-service", folder)
        .expect("the service builds")
}

pub struct Cores(Vec<PathBuf>);

impl Cores {
    pub fn of<'a>(profiles: impl IntoIterator<Item = &'a Path>) -> Self {
        Cores(profiles.into_iter().map(Path::to_path_buf).collect())
    }
}

impl Drop for Cores {
    fn drop(&mut self) {
        let outlived: Vec<u32> = self
            .0
            .iter()
            .flat_map(|profile| {
                kchess_client::launched::stop(profile, STARTING_WITHIN, ENDING_WITHIN)
            })
            .collect();
        if !outlived.is_empty() && !std::thread::panicking() {
            panic!("cores outlived their test: {outlived:?}");
        }
    }
}
