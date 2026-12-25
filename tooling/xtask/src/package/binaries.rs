use std::fs::{self, File};
use std::io;
use std::path::Path;

use kchess_delta::installed;

use crate::util::{Result, root, say};

fn names() -> [String; 4] {
    [
        super::NAME,
        installed::SERVICE,
        installed::CLI,
        installed::VOICE_HELPER,
    ]
    .map(installed::program)
}

fn stockfish_files() -> [String; 2] {
    [installed::program(installed::STOCKFISH), "VERSION".into()]
}

fn export(target: &Path, file: File) -> io::Result<()> {
    let mut archive = tar::Builder::new(file);
    archive.sparse(false);
    for (folder, name) in names()
        .into_iter()
        .map(|name| ("release", name))
        .chain(stockfish_files().map(|name| (super::STOCKFISH_DIR, name)))
    {
        let path = target.join(folder).join(&name);
        let metadata = fs::symlink_metadata(&path)?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err(io::Error::other(format!(
                "{} is not a release file",
                path.display()
            )));
        }
        archive.append_path_with_name(path, name)?;
    }
    archive.into_inner()?.sync_all()
}

fn restore(file: File, target: &Path) -> io::Result<()> {
    fs::create_dir_all(target)?;
    let staged = tempfile::tempdir_in(target)?;
    let names = names();
    let stockfish = stockfish_files();
    let mut archive = tar::Archive::new(file);
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?;
        if !names
            .iter()
            .chain(&stockfish)
            .any(|name| path == Path::new(name))
            || !entry.header().entry_type().is_file()
            || entry.size() == 0
            || staged.path().join(&path).exists()
        {
            return Err(io::Error::other(format!(
                "Unexpected executable in archive: {}",
                path.display()
            )));
        }
        let path = staged.path().join(path);
        entry.unpack(path)?;
    }
    for name in names.iter().chain(&stockfish) {
        let path = staged.path().join(name);
        if !path.is_file() {
            return Err(io::Error::other(format!(
                "Executable archive is missing {name}"
            )));
        }
    }
    let release = target.join("release");
    fs::create_dir_all(&release)?;
    for name in names {
        fs::rename(staged.path().join(&name), release.join(&name))?;
    }
    let destination = target.join(super::STOCKFISH_DIR);
    fs::create_dir_all(&destination)?;
    for name in stockfish {
        fs::rename(staged.path().join(&name), destination.join(&name))?;
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result {
    let target = root().join("target");
    let result = match args {
        [mode, archive] if mode == "export" => {
            say(&format!(
                "Archiving prebuilt release executables in {archive}."
            ));
            File::create(archive).and_then(|file| export(&target, file))
        }
        [mode, archive] if mode == "restore" => {
            say(&format!(
                "Restoring prebuilt release executables from {archive}."
            ));
            File::open(archive).and_then(|file| restore(file, &target))
        }
        _ => return Err("Usage: cargo xtask package-binaries <export|restore> <archive>".into()),
    };
    result.map_err(|cause| format!("Release executables: {cause}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn executables_linked_with_holes_restore() {
        let target = tempfile::tempdir().unwrap();
        let release = target.path().join("release");
        let stockfish = target.path().join(super::super::STOCKFISH_DIR);
        fs::create_dir_all(&release).unwrap();
        fs::create_dir_all(&stockfish).unwrap();
        for name in names() {
            let program = File::create(release.join(name)).unwrap();
            program.set_len(1 << 20).unwrap();
            use std::io::{Seek, SeekFrom, Write};
            let mut program = program;
            program.seek(SeekFrom::End(-1)).unwrap();
            program.write_all(b"x").unwrap();
        }
        for name in stockfish_files() {
            fs::write(stockfish.join(name), "17.1\n").unwrap();
        }
        let archive = target.path().join("executables.tar");
        export(target.path(), File::create(&archive).unwrap()).unwrap();
        let restored = tempfile::tempdir().unwrap();
        restore(File::open(&archive).unwrap(), restored.path()).unwrap();
        for name in names() {
            let program = fs::read(restored.path().join("release").join(name)).unwrap();
            assert_eq!(program.len(), 1 << 20);
            assert_eq!(program.last(), Some(&b'x'));
        }
    }

    #[test]
    fn an_archive_without_stockfish_replaces_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let archive = folder.path().join("executables.tar");
        let mut partial = tar::Builder::new(File::create(&archive).unwrap());
        for name in names() {
            let program = folder.path().join(&name);
            fs::write(&program, "program").unwrap();
            partial.append_path_with_name(program, name).unwrap();
        }
        partial.into_inner().unwrap();
        let target = folder.path().join("target");
        let refused = restore(File::open(&archive).unwrap(), &target).unwrap_err();
        assert!(refused.to_string().contains("missing"), "{refused}");
        assert!(!target.join("release").exists());
    }
}
