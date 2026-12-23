#![cfg_attr(target_os = "macos", allow(dead_code))]

use crate::util::Result;

const SHT_DYNAMIC: u32 = 6;
const SHT_DYNSYM: u32 = 11;
const SHT_VERNEED: u32 = 0x6fff_fffe;
const SHT_VERSYM: u32 = 0x6fff_ffff;
const DT_NULL: u64 = 0;
const DT_NEEDED: u64 = 1;
const SYMBOL_BYTES: usize = 24;
const FIRST_X64_GLIBC: &str = "GLIBC_2.2.5";
const SAME_SINCE_THE_FIRST: [&str; 2] = ["hypot", "hypotf"];

#[derive(Debug, PartialEq, Eq)]
pub struct Needs {
    pub libraries: Vec<String>,
    pub glibc: Option<(u32, u32)>,
}

struct Section {
    kind: u32,
    at: usize,
    size: usize,
    link: usize,
    entries: usize,
}

struct Version {
    at: usize,
    index: u16,
    name: String,
}

struct Elf<'a> {
    bytes: &'a [u8],
    sections: Vec<Section>,
}

impl<'a> Elf<'a> {
    fn read(bytes: &'a [u8]) -> Result<Elf<'a>> {
        if bytes.get(..6) != Some(b"\x7fELF\x02\x01".as_slice()) {
            return Err("not a 64-bit little-endian ELF file".into());
        }
        let headers = read_u64(bytes, 0x28)? as usize;
        let size = read_u16(bytes, 0x3a)? as usize;
        let count = read_u16(bytes, 0x3c)? as usize;
        let sections = (0..count)
            .map(|index| {
                let at = headers + index * size;
                Ok(Section {
                    kind: read_u32(bytes, at + 4)?,
                    at: read_u64(bytes, at + 0x18)? as usize,
                    size: read_u64(bytes, at + 0x20)? as usize,
                    link: read_u32(bytes, at + 0x28)? as usize,
                    entries: read_u32(bytes, at + 0x2c)? as usize,
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Elf { bytes, sections })
    }

    fn of_kind(&self, kind: u32) -> Option<&Section> {
        self.sections.iter().find(|section| section.kind == kind)
    }

    fn strings_of(&self, section: &Section) -> Result<(usize, &'a [u8])> {
        let strings = self
            .sections
            .get(section.link)
            .ok_or("a section names no string table")?;
        self.bytes
            .get(strings.at..strings.at + strings.size)
            .map(|found| (strings.at, found))
            .ok_or_else(|| "the dynamic string table is past the end of the file".into())
    }

    fn libraries(&self) -> Result<Vec<String>> {
        let mut libraries = Vec::new();
        let Some(dynamic) = self.of_kind(SHT_DYNAMIC) else {
            return Ok(libraries);
        };
        let (_, strings) = self.strings_of(dynamic)?;
        for entry in (dynamic.at..dynamic.at + dynamic.size).step_by(16) {
            match read_u64(self.bytes, entry)? {
                DT_NULL => break,
                DT_NEEDED => {
                    let name = read_u64(self.bytes, entry + 8)? as usize;
                    libraries.push(string_at(strings, name)?);
                }
                _ => {}
            }
        }
        Ok(libraries)
    }

    fn versions(&self) -> Result<Vec<Version>> {
        let mut versions = Vec::new();
        let Some(needed) = self.of_kind(SHT_VERNEED) else {
            return Ok(versions);
        };
        let (_, strings) = self.strings_of(needed)?;
        let mut library = needed.at;
        for _ in 0..needed.entries {
            let count = read_u16(self.bytes, library + 2)?;
            let mut at = library + read_u32(self.bytes, library + 8)? as usize;
            for _ in 0..count {
                versions.push(Version {
                    at,
                    index: read_u16(self.bytes, at + 6)?,
                    name: string_at(strings, read_u32(self.bytes, at + 8)? as usize)?,
                });
                at += read_u32(self.bytes, at + 12)? as usize;
            }
            library += read_u32(self.bytes, library + 12)? as usize;
        }
        Ok(versions)
    }

    fn symbols_of(&self, version: &Version) -> Result<Vec<String>> {
        let (Some(symbols), Some(indexes)) = (self.of_kind(SHT_DYNSYM), self.of_kind(SHT_VERSYM))
        else {
            return Ok(Vec::new());
        };
        let (_, strings) = self.strings_of(symbols)?;
        let mut named = Vec::new();
        for symbol in 0..symbols.size / SYMBOL_BYTES {
            if read_u16(self.bytes, indexes.at + symbol * 2)? & 0x7fff == version.index {
                let name = read_u32(self.bytes, symbols.at + symbol * SYMBOL_BYTES)? as usize;
                named.push(string_at(strings, name)?);
            }
        }
        Ok(named)
    }
}

pub fn needs(elf: &[u8]) -> Result<Needs> {
    let elf = Elf::read(elf)?;
    Ok(Needs {
        libraries: elf.libraries()?,
        glibc: elf
            .versions()?
            .iter()
            .filter_map(|version| glibc_version(version.name.as_bytes()))
            .max(),
    })
}

pub fn use_first_versions(program: &mut [u8]) -> Result {
    let elf = Elf::read(program)?;
    let Some(needed) = elf.of_kind(SHT_VERNEED) else {
        return Ok(());
    };
    let (_, strings) = elf.strings_of(needed)?;
    let Some(first) = position_of(strings, FIRST_X64_GLIBC) else {
        return Ok(());
    };
    let mut older = Vec::new();
    for version in elf.versions()? {
        let symbols = elf.symbols_of(&version)?;
        let same = |name: &String| SAME_SINCE_THE_FIRST.contains(&name.as_str());
        if !symbols.is_empty() && symbols.iter().all(same) {
            older.push(version.at);
        }
    }
    for at in older {
        program[at..at + 4].copy_from_slice(&version_hash(FIRST_X64_GLIBC).to_le_bytes());
        program[at + 8..at + 12].copy_from_slice(&(first as u32).to_le_bytes());
    }
    Ok(())
}

fn position_of(strings: &[u8], name: &str) -> Option<usize> {
    let whole = [b"\0", name.as_bytes(), b"\0"].concat();
    strings
        .windows(whole.len())
        .position(|found| found == whole)
        .map(|at| at + 1)
}

fn version_hash(name: &str) -> u32 {
    name.bytes().fold(0u32, |hash, byte| {
        let hash = (hash << 4).wrapping_add(u32::from(byte));
        let high = hash & 0xf000_0000;
        (hash ^ (high >> 24)) & !high
    })
}

fn glibc_version(name: &[u8]) -> Option<(u32, u32)> {
    let version = std::str::from_utf8(name.strip_prefix(b"GLIBC_")?).ok()?;
    let mut parts = version.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    Some((major, minor))
}

fn string_at(strings: &[u8], at: usize) -> Result<String> {
    let rest = strings
        .get(at..)
        .ok_or("a library name is past the dynamic string table")?;
    let end = rest
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(rest.len());
    Ok(String::from_utf8_lossy(&rest[..end]).into_owned())
}

fn bytes<const N: usize>(elf: &[u8], at: usize) -> Result<[u8; N]> {
    elf.get(at..at + N)
        .and_then(|slice| slice.try_into().ok())
        .ok_or_else(|| "the ELF file is cut short".to_string())
}

fn read_u16(elf: &[u8], at: usize) -> Result<u16> {
    bytes(elf, at).map(u16::from_le_bytes)
}

fn read_u32(elf: &[u8], at: usize) -> Result<u32> {
    bytes(elf, at).map(u32::from_le_bytes)
}

fn read_u64(elf: &[u8], at: usize) -> Result<u64> {
    bytes(elf, at).map(u64::from_le_bytes)
}

#[cfg(test)]
pub fn fake_elf(libraries: &[&str], versions: &[&str]) -> Vec<u8> {
    let unused: Vec<(&str, &[&str])> = versions.iter().map(|name| (*name, &[][..])).collect();
    fake_program(libraries, &unused)
}

#[cfg(test)]
pub fn fake_program(libraries: &[&str], versions: &[(&str, &[&str])]) -> Vec<u8> {
    let mut strings = vec![0u8];
    let mut text = |name: &str| {
        let at = strings.len() as u32;
        strings.extend_from_slice(name.as_bytes());
        strings.push(0);
        at
    };
    let mut dynamic = Vec::new();
    for name in libraries {
        dynamic.extend_from_slice(&DT_NEEDED.to_le_bytes());
        dynamic.extend_from_slice(&u64::from(text(name)).to_le_bytes());
    }
    dynamic.extend_from_slice(&[0; 16]);
    let mut needed = Vec::new();
    needed.extend_from_slice(&1u16.to_le_bytes());
    needed.extend_from_slice(&(versions.len() as u16).to_le_bytes());
    needed.extend_from_slice(&text("libc.so.6").to_le_bytes());
    needed.extend_from_slice(&16u32.to_le_bytes());
    needed.extend_from_slice(&0u32.to_le_bytes());
    let mut symbols = vec![0u8; SYMBOL_BYTES];
    let mut indexes = vec![0u8; 2];
    for (index, (version, names)) in (2u16..).zip(versions) {
        needed.extend_from_slice(&version_hash(version).to_le_bytes());
        needed.extend_from_slice(&0u16.to_le_bytes());
        needed.extend_from_slice(&index.to_le_bytes());
        needed.extend_from_slice(&text(version).to_le_bytes());
        needed.extend_from_slice(&16u32.to_le_bytes());
        for name in *names {
            symbols.extend_from_slice(&text(name).to_le_bytes());
            symbols.resize(symbols.len() + SYMBOL_BYTES - 4, 0);
            indexes.extend_from_slice(&index.to_le_bytes());
        }
    }
    let mut elf = vec![0u8; 64];
    elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
    let mut headers = vec![0u8; 64];
    for (kind, body, entries) in [
        (3, strings, 0u32),
        (SHT_DYNAMIC, dynamic, 0),
        (SHT_VERNEED, needed, 1),
        (SHT_DYNSYM, symbols, 0),
        (SHT_VERSYM, indexes, 0),
    ] {
        let mut header = [0u8; 64];
        header[4..8].copy_from_slice(&kind.to_le_bytes());
        header[0x18..0x20].copy_from_slice(&(elf.len() as u64).to_le_bytes());
        header[0x20..0x28].copy_from_slice(&(body.len() as u64).to_le_bytes());
        header[0x28..0x2c].copy_from_slice(&1u32.to_le_bytes());
        header[0x2c..0x30].copy_from_slice(&entries.to_le_bytes());
        headers.extend_from_slice(&header);
        elf.extend_from_slice(&body);
    }
    let headers_at = elf.len() as u64;
    elf[0x28..0x30].copy_from_slice(&headers_at.to_le_bytes());
    elf[0x3a..0x3c].copy_from_slice(&64u16.to_le_bytes());
    elf[0x3c..0x3e].copy_from_slice(&6u16.to_le_bytes());
    elf.extend_from_slice(&headers);
    elf
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_reads_the_libraries_and_the_newest_glibc() {
        let elf = fake_elf(
            &["libxkbcommon-x11.so.0", "libc.so.6"],
            &["GLIBC_2.2.5", "GLIBC_2.39", "GLIBC_2.4", "GLIBC_PRIVATE"],
        );
        assert_eq!(
            needs(&elf).unwrap(),
            Needs {
                libraries: vec!["libxkbcommon-x11.so.0".into(), "libc.so.6".into()],
                glibc: Some((2, 39)),
            }
        );
    }

    #[test]
    fn a_function_unchanged_since_the_first_glibc_asks_for_no_newer_one() {
        let versions = |newest: &'static [&'static str]| {
            let mut program = fake_program(
                &["libc.so.6"],
                &[
                    (FIRST_X64_GLIBC, &["memcpy"]),
                    ("GLIBC_2.34", &["dlopen"]),
                    ("GLIBC_2.35", newest),
                ],
            );
            use_first_versions(&mut program).unwrap();
            needs(&program).unwrap().glibc
        };
        assert_eq!(versions(&["hypot", "hypotf"]), Some((2, 34)));
        assert_eq!(
            versions(&["hypot", "_dl_find_object"]),
            Some((2, 35)),
            "another function of that version still needs it"
        );
    }

    #[test]
    fn a_version_is_named_by_the_hash_the_loader_compares() {
        assert_eq!(version_hash("GLIBC_2.2.5"), 0x0969_1a75);
        assert_eq!(version_hash("GLIBC_2.34"), 0x0696_91b4);
    }

    #[test]
    fn needs_refuses_what_is_not_an_elf_file() {
        assert!(needs(b"#!/bin/sh\n").is_err());
        assert!(needs(&fake_elf(&["libc.so.6"], &[])[..80]).is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn needs_reads_this_test_program() {
        let elf = std::fs::read(std::env::current_exe().unwrap()).unwrap();
        let needs = needs(&elf).unwrap();
        assert!(needs.libraries.iter().any(|name| name == "libc.so.6"));
        assert!(needs.glibc.is_some());
    }
}
