use std::path::Path;

use base64::Engine as _;
use sha2::Digest as _;

use crate::util::{Result, output, say};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pinned {
    pub manifest: &'static str,
    pub name: &'static str,
    pub size: u64,
    pub sha256: &'static str,
    pub sha512: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct Step {
    pub tag: &'static str,
    pub files: &'static [Pinned],
}

pub const STEP: Step = Step {
    tag: "v2026.11.4",
    files: &[
        Pinned {
            manifest: "latest-mac.yml",
            name: "KChess-2026.11.4-mac-arm64.zip",
            size: 120421156,
            sha256: "7aaec152573d3d853ea48b87d78fbdc1dc58af93606ff4162585f0bc1e704f9c",
            sha512: "7pN5eUJF2PSVNivhRMdRMRqx5Bgf0jSlYE2VwkQYH7BCrtMWS7MXzOMph/vE4joOCR3qVlBc91cSnMPakjULpw==",
        },
        Pinned {
            manifest: "latest-mac.yml",
            name: "KChess-2026.11.4-mac-arm64.dmg",
            size: 120946147,
            sha256: "a5422e4a8849e0f00c7218b23eb2501e7917a3fed1fb2a2fe1ee90cc748f14f5",
            sha512: "oMmbLh6kmwYFNWCvLopNTJRO2CiHtoANLwJYuDm9aaT9JM37Xb2BkW10DtvbEEwbNCX+3idLBiCfqpQYKkA+7w==",
        },
        Pinned {
            manifest: "latest.yml",
            name: "KChess-2026.11.4-win-x64.exe",
            size: 112831401,
            sha256: "103e75ccf1cb4d68ff15a92e6bb60163378143e3213768da2fdd68c4ef86425c",
            sha512: "cRbGt7YYkgG01oPyftWqfwYvIYeD6oXov5m9+9TP/Td1QflYRo4+svTjG7qm55g58b3exdOkQvsD2YGPnKachg==",
        },
        Pinned {
            manifest: "latest-linux.yml",
            name: "KChess-2026.11.4-linux-x86_64.AppImage",
            size: 131537400,
            sha256: "9ac4e968663829cbf4d280ba8894fa917aa256b157e583c4b9d02b151ba36d4b",
            sha512: "O9UqcRMfH8oc1OaOIVO48E82kcjQPf7eQkJumBUAKg3QJiaA/9/PuWCeD+NE/4HvlZgUNPlAdR7rTHwW9YISNA==",
        },
        Pinned {
            manifest: "latest-linux.yml",
            name: "KChess-2026.11.4-linux-amd64.deb",
            size: 136720666,
            sha256: "1a285e5fa8d189b980d8db8a7a1b563c9aed84607070b9b6bf3dc2aee56980da",
            sha512: "8kzptm+sFzx1UhOsefMN/yLWUHQE2zMHchpgZEfafXN07BUzaRenv2taoxCstciuqIkTyaEHwRW97Qp4nxjNuQ==",
        },
    ],
};

const MANIFESTS: [&str; 3] = ["latest-mac.yml", "latest.yml", "latest-linux.yml"];

pub fn manifest_text(step: &Step, manifest: &str, version: &str, release_date: &str) -> String {
    let files: Vec<&Pinned> = step
        .files
        .iter()
        .filter(|file| file.manifest == manifest)
        .collect();
    let url = |file: &Pinned| format!("../{}/{}", step.tag, file.name);
    let mut out = format!("version: {version}\nfiles:\n");
    for file in &files {
        out.push_str(&format!(
            "  - url: {}\n    sha512: {}\n    size: {}\n",
            url(file),
            file.sha512,
            file.size
        ));
    }
    if let Some(first) = files.first() {
        out.push_str(&format!("path: {}\nsha512: {}\n", url(first), first.sha512));
    }
    out.push_str(&format!("releaseDate: '{release_date}'\n"));
    out
}

pub fn check_step(step: &Step) -> Result {
    let version = crate::release::tag_version(step.tag)?;
    for manifest in MANIFESTS {
        if !step.files.iter().any(|file| file.manifest == manifest) {
            return Err(format!("The step names no file for {manifest}."));
        }
    }
    for file in step.files {
        if kchess_delta::Asset::parse(file.name).is_none_or(|(_, of, _)| of != version) {
            return Err(format!(
                "{} is not one of {}'s installers.",
                file.name, step.tag
            ));
        }
        if file.sha256.len() != 64 || file.size == 0 {
            return Err(format!("{} is pinned incompletely.", file.name));
        }
        base64::engine::general_purpose::STANDARD
            .decode(file.sha512)
            .ok()
            .filter(|digest| digest.len() == 64)
            .ok_or_else(|| format!("{}'s sha512 is not base64 of 64 bytes.", file.name))?;
    }
    Ok(())
}

pub fn matches(file: &Pinned, bytes: &[u8]) -> Result {
    if bytes.len() as u64 != file.size {
        return Err(format!(
            "{} is {} bytes, not the pinned {}.",
            file.name,
            bytes.len(),
            file.size
        ));
    }
    if kchess_delta::digest(bytes) != file.sha256 {
        return Err(format!("{}'s SHA-256 is not the pinned one.", file.name));
    }
    let sha512 = base64::engine::general_purpose::STANDARD.encode(sha2::Sha512::digest(bytes));
    if sha512 != file.sha512 {
        return Err(format!("{}'s SHA-512 is not the pinned one.", file.name));
    }
    Ok(())
}

pub fn check_sums(step: &Step, key: &[u8], sums: &[u8], signature: &str) -> Result {
    kchess_delta::sums::verify(key, sums, signature).map_err(|unsigned| match unsigned {
        kchess_delta::sums::Unsigned::Unreadable => {
            "The step's checksum signature is not base64.".to_string()
        }
        kchess_delta::sums::Unsigned::NotTheKeys => {
            "The step's SHA256SUMS.txt is not signed by the release key.".to_string()
        }
    })?;
    let text = String::from_utf8_lossy(sums);
    for file in step.files {
        if crate::sums::listed(&text, file.name) != [file.sha256] {
            return Err(format!(
                "The step's SHA256SUMS.txt does not list {} with its pinned digest.",
                file.name
            ));
        }
    }
    Ok(())
}

fn download(tag: &str, name: &str, into: &Path) -> Result<Vec<u8>> {
    let repo = crate::util::repository();
    output(
        "gh",
        &[
            "release",
            "download",
            tag,
            "--repo",
            &repo,
            "--pattern",
            name,
            "--dir",
            &into.to_string_lossy(),
            "--clobber",
        ],
    )
    .map_err(|cause| format!("The step's {name} could not be downloaded: {cause}"))?;
    std::fs::read(into.join(name)).map_err(|cause| format!("{name}: {cause}"))
}

pub fn write(packages: &Path) -> Result {
    let step = STEP;
    check_step(&step)?;
    let key = crate::update_key::require_public_key()?;
    let work = tempfile::tempdir().map_err(|cause| cause.to_string())?;
    let sums = download(step.tag, crate::sums::FILE, work.path())?;
    let signature = download(step.tag, crate::sums::SIGNATURE, work.path())?;
    check_sums(&step, &key, &sums, &String::from_utf8_lossy(&signature))?;
    for file in step.files {
        let bytes = download(step.tag, file.name, work.path())?;
        matches(file, &bytes)?;
        say(&format!("{} matches the pinned step.", file.name));
    }
    let version = crate::util::version()?;
    let date = kchess_domain::calendar::iso_millis(crate::util::unix_now() * 1000)
        .ok_or("The clock is outside the years a manifest can name.")?;
    std::fs::create_dir_all(packages).map_err(|cause| cause.to_string())?;
    for manifest in MANIFESTS {
        std::fs::write(
            packages.join(manifest),
            manifest_text(&step, manifest, &version, &date),
        )
        .map_err(|cause| cause.to_string())?;
    }
    say(&format!(
        "Wrote the Electron manifests: {version} installs {}.",
        step.tag
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_step_is_frozen() {
        let pins: Vec<String> = STEP
            .files
            .iter()
            .map(|file| {
                format!(
                    "{} {} {} {}",
                    file.manifest, file.name, file.size, file.sha256
                )
            })
            .collect();
        assert_eq!(
            STEP.tag, "v2026.11.4",
            "the Electron step is frozen: never change STEP"
        );
        assert_eq!(
            kchess_delta::digest(pins.join("\n").as_bytes()),
            "b693b6f10b7b8fc0537ca67b15b3cd0da8a1454393bf6820c8752566b76662b1",
            "the Electron step is frozen: never change STEP's files"
        );
    }
    use ring::signature::KeyPair as _;

    fn pinned(manifest: &'static str, name: &'static str, bytes: &[u8]) -> Pinned {
        Pinned {
            manifest,
            name,
            size: bytes.len() as u64,
            sha256: kchess_delta::digest(bytes).leak(),
            sha512: Box::leak(
                base64::engine::general_purpose::STANDARD
                    .encode(sha2::Sha512::digest(bytes))
                    .into_boxed_str(),
            ),
        }
    }

    fn step() -> Step {
        Step {
            tag: "v2026.11.4",
            files: Box::leak(Box::new([
                pinned("latest-mac.yml", "KChess-2026.11.4-mac-arm64.zip", b"zip"),
                pinned("latest.yml", "KChess-2026.11.4-win-x64.exe", b"exe"),
                pinned(
                    "latest-linux.yml",
                    "KChess-2026.11.4-linux-x86_64.AppImage",
                    b"appimage",
                ),
                pinned(
                    "latest-linux.yml",
                    "KChess-2026.11.4-linux-amd64.deb",
                    b"deb",
                ),
            ])),
        }
    }

    #[test]
    fn the_step_names_only_its_own_installers() {
        let mut bad = step();
        let mut files = bad.files.to_vec();
        files[1].name = "KChess-2026.12.0-win-x64.exe";
        bad.files = Box::leak(files.into_boxed_slice());
        assert!(check_step(&bad).is_err());
        let mut manifest = step();
        let mut files = manifest.files.to_vec();
        files[0].name = "latest-mac.yml";
        manifest.files = Box::leak(files.into_boxed_slice());
        assert!(check_step(&manifest).is_err());

        for (sha256, size) in [("ab", 3), (step().files[0].sha256, 0)] {
            let mut incomplete = step();
            let mut files = incomplete.files.to_vec();
            files[0].sha256 = sha256;
            files[0].size = size;
            incomplete.files = Box::leak(files.into_boxed_slice());
            assert!(
                check_step(&incomplete)
                    .unwrap_err()
                    .contains("pinned incompletely")
            );
        }

        let mut missing = step();
        missing.files = &missing.files[..1];
        assert!(check_step(&missing).unwrap_err().contains("latest.yml"));
    }

    #[test]
    fn a_release_fails_when_the_steps_bytes_differ() {
        let step = step();
        assert_eq!(matches(&step.files[0], b"zip"), Ok(()));
        assert!(matches(&step.files[0], b"zap").is_err());
        assert!(matches(&step.files[0], b"zip!").is_err());
    }

    #[test]
    fn the_steps_checksums_must_be_signed_and_list_each_file() {
        let step = step();
        let random = ring::rand::SystemRandom::new();
        let pkcs8 = ring::signature::Ed25519KeyPair::generate_pkcs8(&random).unwrap();
        let pair = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let key = pair.public_key().as_ref().to_vec();
        let sums: String = step
            .files
            .iter()
            .map(|file| format!("{}  {}\n", file.sha256, file.name))
            .collect();
        let sign = |text: &str| {
            base64::engine::general_purpose::STANDARD.encode(pair.sign(text.as_bytes()).as_ref())
        };
        assert_eq!(
            check_sums(&step, &key, sums.as_bytes(), &sign(&sums)),
            Ok(())
        );
        let other = ring::signature::Ed25519KeyPair::from_pkcs8(
            ring::signature::Ed25519KeyPair::generate_pkcs8(&random)
                .unwrap()
                .as_ref(),
        )
        .unwrap();
        let signed_by_another_key =
            base64::engine::general_purpose::STANDARD.encode(other.sign(sums.as_bytes()).as_ref());
        assert!(check_sums(&step, &key, sums.as_bytes(), &signed_by_another_key).is_err());
        let another_digest = sums.replacen(step.files[0].sha256, &"0".repeat(64), 1);
        assert!(
            check_sums(
                &step,
                &key,
                another_digest.as_bytes(),
                &sign(&another_digest)
            )
            .is_err()
        );
    }
}
