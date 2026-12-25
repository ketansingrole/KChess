pub(crate) use kchess_upstream::stockfish as shipped;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Release,
    Commit { branch: &'static str },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pin {
    pub name: &'static str,
    pub repo: &'static str,
    pub version: &'static str,
    pub file: &'static str,
    pub sha256: &'static str,
    pub source: Source,
}

impl Pin {
    pub fn url(&self) -> String {
        let Pin {
            repo,
            version,
            file,
            ..
        } = self;
        match self.source {
            Source::Release => {
                format!("https://github.com/{repo}/releases/download/{version}/{file}")
            }
            Source::Commit { .. } => format!("https://codeload.github.com/{repo}/tar.gz/{version}"),
        }
    }
}

pub const APPIMAGETOOL: Pin = Pin {
    name: "appimagetool",
    repo: "AppImage/appimagetool",
    version: "1.9.1",
    file: "appimagetool-x86_64.AppImage",
    sha256: "ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0",
    source: Source::Release,
};

pub const APPIMAGE_RUNTIME: Pin = Pin {
    name: "the AppImage runtime",
    repo: "AppImage/type2-runtime",
    version: "20251108",
    file: "runtime-x86_64",
    sha256: "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d",
    source: Source::Release,
};

pub const FAIRY_STOCKFISH: Pin = Pin {
    name: "Fairy-Stockfish",
    repo: "fairy-stockfish/Fairy-Stockfish",
    version: "4779441312a5ddfbee5e340ce46a6b95d23cd421",
    file: "Fairy-Stockfish.tar.gz",
    sha256: "82cdabd255275fb8b948d92052cf200980d415ddb5ce8a1fade16c510f93ca3a",
    source: Source::Commit { branch: "master" },
};

pub const VOSK_MACOS: Pin = Pin {
    name: "libvosk for macOS",
    repo: "alphacep/vosk-api",
    version: "v0.3.42",
    file: "vosk-osx-0.3.42.zip",
    sha256: "65395f196c9d0583d79949142b25560acaf9c295f36284e18433097f3adb0ea1",
    source: Source::Release,
};
pub const VOSK_LINUX_X64: Pin = Pin {
    name: "libvosk for Linux",
    repo: "alphacep/vosk-api",
    version: "v0.3.45",
    file: "vosk-linux-x86_64-0.3.45.zip",
    sha256: "bbdc8ed85c43979f6443142889770ea95cbfbc56cffb5c5dcd73afa875c5fbb2",
    source: Source::Release,
};
pub const VOSK_WINDOWS_X64: Pin = Pin {
    name: "libvosk for Windows",
    repo: "alphacep/vosk-api",
    version: "v0.3.45",
    file: "vosk-win64-0.3.45.zip",
    sha256: "f1dcc9cca460630f81ea8f71794f69c80bed6556d2a4e6237b5785e1d2dff34b",
    source: Source::Release,
};

pub const ASC_MACOS_ARM64: Pin = Pin {
    name: "asc for Apple silicon",
    repo: "rorkai/App-Store-Connect-CLI",
    version: "7.21.5",
    file: "asc_7.21.5_macOS_arm64",
    sha256: "19c7de268c95de21244ab02f6be4d44e3afd5fa9a588d30fe7b159e6ea836a92",
    source: Source::Release,
};
pub const ASC_MACOS_X64: Pin = Pin {
    name: "asc for Intel Macs",
    repo: "rorkai/App-Store-Connect-CLI",
    version: "7.21.5",
    file: "asc_7.21.5_macOS_amd64",
    sha256: "bb22275d59d721597c674ff7826500e899d3dcc3643c2a798af42e2c830cbeed",
    source: Source::Release,
};

const NEXTEST: &str = "cargo-nextest-0.9.154";

pub const NEXTEST_LINUX_X64: Pin = Pin {
    name: "cargo-nextest for Linux",
    repo: "nextest-rs/nextest",
    version: NEXTEST,
    file: "cargo-nextest-0.9.154-x86_64-unknown-linux-gnu.tar.gz",
    sha256: "4168dffaa1d41dd9490c7027e4f59fe654d0a139cebcc96bf418d42c7c4b0e31",
    source: Source::Release,
};
pub const NEXTEST_MACOS: Pin = Pin {
    name: "cargo-nextest for macOS",
    repo: "nextest-rs/nextest",
    version: NEXTEST,
    file: "cargo-nextest-0.9.154-universal-apple-darwin.tar.gz",
    sha256: "0418664e66de28e13d9e2cf8c3e0db947b2f59c6d5133c593538aef4e23f4ca8",
    source: Source::Release,
};

pub fn stockfish_tag() -> &'static str {
    shipped::SHIPPED.tag
}

pub fn stockfish() -> Vec<Pin> {
    let mut pins: Vec<Pin> = Vec::new();
    for (_, _, file, sha256) in shipped::SHIPPED.assets {
        if pins.iter().all(|pin| pin.file != *file) {
            pins.push(Pin {
                name: "Stockfish",
                repo: "official-stockfish/Stockfish",
                version: shipped::SHIPPED.tag,
                file,
                sha256,
                source: Source::Release,
            });
        }
    }
    pins
}

pub fn all() -> Vec<(Pin, &'static str)> {
    let here = "tooling/xtask/src/pinned.rs";
    let mut pins: Vec<(Pin, &'static str)> = [
        APPIMAGETOOL,
        APPIMAGE_RUNTIME,
        FAIRY_STOCKFISH,
        VOSK_MACOS,
        VOSK_LINUX_X64,
        VOSK_WINDOWS_X64,
        NEXTEST_LINUX_X64,
        NEXTEST_MACOS,
    ]
    .into_iter()
    .map(|pin| (pin, here))
    .collect();
    pins.extend(
        [ASC_MACOS_ARM64, ASC_MACOS_X64]
            .into_iter()
            .map(|pin| (pin, ".github/actions/install-asc/action.yml")),
    );
    pins.extend(
        stockfish()
            .into_iter()
            .map(|pin| (pin, "crates/kchess-upstream/src/stockfish.rs")),
    );
    pins
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pin_is_a_digest_and_its_file_exists() {
        for (pin, file) in all() {
            assert_eq!(pin.sha256.len(), 64, "{}", pin.name);
            assert!(
                pin.sha256
                    .bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
                "{}",
                pin.name
            );
            assert!(crate::util::root().join(file).is_file(), "{file}");
        }
        assert_eq!(
            APPIMAGE_RUNTIME.url(),
            "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64"
        );
        assert_eq!(
            FAIRY_STOCKFISH.url(),
            format!(
                "https://codeload.github.com/fairy-stockfish/Fairy-Stockfish/tar.gz/{}",
                FAIRY_STOCKFISH.version
            )
        );
        let stockfish = stockfish();
        assert!(stockfish.len() >= 4, "{stockfish:?}");
        assert!(
            stockfish
                .iter()
                .all(|pin| pin.version == shipped::SHIPPED.tag)
        );
    }

    #[test]
    fn the_asc_action_installs_the_pinned_releases() {
        let file = ".github/actions/install-asc/action.yml";
        let action = std::fs::read_to_string(crate::util::root().join(file)).unwrap();
        for pin in [ASC_MACOS_ARM64, ASC_MACOS_X64] {
            assert!(
                action.contains(&format!("url='{}'", pin.url())),
                "{}",
                pin.name
            );
            assert!(
                action.contains(&format!("sha256='{}'", pin.sha256)),
                "{}",
                pin.name
            );
        }
        assert_eq!(
            action.matches("url='").count(),
            2,
            "{file} names an unpinned asc"
        );
        assert_eq!(
            action.matches("sha256='").count(),
            2,
            "{file} names an unpinned asc"
        );
    }
}
