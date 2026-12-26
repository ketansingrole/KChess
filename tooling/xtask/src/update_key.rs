use std::path::Path;

use base64::Engine as _;
use kchess_delta::sums;
use ring::signature::{Ed25519KeyPair, KeyPair as _};

use crate::util::{Result, root, say};

const SECRET: &str = "KCHESS_UPDATE_SIGNING_KEY";

fn key_file() -> std::path::PathBuf {
    root().join("apps/gpui/update-key.pub")
}

pub fn public_key() -> Option<Vec<u8>> {
    sums::parse_key(&std::fs::read_to_string(key_file()).ok()?)
}

pub fn require_public_key() -> Result<Vec<u8>> {
    public_key().ok_or_else(|| {
        "apps/gpui/update-key.pub holds no release key, so installed apps could not tell a \
         release's checksums from replaced ones. Run `cargo xtask update-key`."
            .into()
    })
}

pub fn generate(secret: &Path) -> Result {
    if public_key().is_some() {
        return Err(
            "apps/gpui/update-key.pub already holds a key. Replacing it locks out every \
             installed app's updates: remove it by hand only if the secret is lost."
                .into(),
        );
    }
    let absolute = std::path::absolute(secret).map_err(|cause| cause.to_string())?;
    if absolute.starts_with(root()) {
        return Err("Write the secret key outside the repository.".into());
    }
    let random = ring::rand::SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&random)
        .map_err(|_| "Could not generate a key".to_string())?;
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .map_err(|_| "Could not read the generated key".to_string())?;
    let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
    write_private(&absolute, &encode(pkcs8.as_ref()))?;
    let mut text = std::fs::read_to_string(key_file()).map_err(|cause| cause.to_string())?;
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&encode(pair.public_key().as_ref()));
    text.push('\n');
    std::fs::write(key_file(), text).map_err(|cause| cause.to_string())?;
    say(&format!(
        "Wrote the public key to apps/gpui/update-key.pub and the secret to {}.\n\
         Store the secret as the `release` environment's {SECRET} \
         (gh secret set {SECRET} --env release < {}), keep a copy in a password manager, \
         delete the file, and commit update-key.pub.",
        absolute.display(),
        absolute.display()
    ));
    Ok(())
}

fn write_private(path: &Path, text: &str) -> Result {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(path)
        .map_err(|cause| format!("Could not create {}: {cause}", path.display()))?;
    file.write_all(text.as_bytes())
        .map_err(|cause| cause.to_string())
}

pub fn sign(file: &Path) -> Result {
    sign_with(file, std::env::var(SECRET).ok(), &require_public_key()?)
}

fn sign_with(file: &Path, secret: Option<String>, public: &[u8]) -> Result {
    let secret = secret.ok_or_else(|| format!("{SECRET} is not set."))?;
    let pkcs8 = base64::engine::general_purpose::STANDARD
        .decode(secret.trim())
        .map_err(|_| format!("{SECRET} is not base64."))?;
    let pair = Ed25519KeyPair::from_pkcs8(&pkcs8)
        .map_err(|_| format!("{SECRET} is not an Ed25519 key."))?;
    let sums = std::fs::read(file).map_err(|cause| format!("{}: {cause}", file.display()))?;
    let signature = signature_of(&pair, &sums);
    check(public, &sums, &signature)?;
    let target = file.with_file_name(sums::SIGNATURE);
    std::fs::write(&target, format!("{signature}\n")).map_err(|cause| cause.to_string())?;
    say(&format!("Signed {}", file.display()));
    Ok(())
}

fn signature_of(pair: &Ed25519KeyPair, bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(pair.sign(bytes).as_ref())
}

fn check(public: &[u8], bytes: &[u8], signature: &str) -> Result {
    sums::verify(public, bytes, signature).map_err(|_| {
        format!("{SECRET} does not match apps/gpui/update-key.pub: the app would refuse it.")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_release_key_is_the_committed_one() {
        require_public_key().unwrap();
    }

    #[test]
    fn the_checksums_are_signed_by_the_release_key_only() {
        let random = ring::rand::SystemRandom::new();
        let ours = Ed25519KeyPair::generate_pkcs8(&random).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(ours.as_ref()).unwrap();
        let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        let dir = tempfile::tempdir().unwrap();
        let sums = dir.path().join(sums::FILE);
        std::fs::write(&sums, "abc  KChess.deb\n").unwrap();
        let signature = dir.path().join(sums::SIGNATURE);
        let theirs = Ed25519KeyPair::generate_pkcs8(&random).unwrap();
        assert!(
            sign_with(
                &sums,
                Some(encode(theirs.as_ref())),
                pair.public_key().as_ref()
            )
            .unwrap_err()
            .contains("does not match")
        );
        assert!(sign_with(&sums, None, pair.public_key().as_ref()).is_err());
        assert!(!signature.exists());
        sign_with(
            &sums,
            Some(encode(ours.as_ref())),
            pair.public_key().as_ref(),
        )
        .unwrap();
        let written = std::fs::read_to_string(&signature).unwrap();
        assert!(
            check(
                pair.public_key().as_ref(),
                b"abc  KChess.deb\n",
                written.trim()
            )
            .is_ok()
        );
    }
}
