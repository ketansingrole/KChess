#![cfg_attr(target_os = "macos", allow(dead_code))]

use crate::util::Result;

const SHT_DYNAMIC: u32 = 6;
const DT_NULL: u64 = 0;
const DT_NEEDED: u64 = 1;

#[derive(Debug, PartialEq, Eq)]
pub struct Needs {
    pub libraries: Vec<String>,
    pub glibc: Option<(u32, u32)>,
}

pub fn needs(elf: &[u8]) -> Result<Needs> {
    if elf.get(..6) != Some(b"\x7fELF\x02\x01".as_slice()) {
        return Err("not a 64-bit little-endian ELF file".into());
    }
    let section_headers = read_u64(elf, 0x28)? as usize;
    let entry_size = read_u16(elf, 0x3a)? as usize;
    let count = read_u16(elf, 0x3c)? as usize;
    let section = |index: usize| -> Result<(u32, usize, usize, usize)> {
        let at = section_headers + index * entry_size;
        Ok((
            read_u32(elf, at + 4)?,
            read_u64(elf, at + 0x18)? as usize,
            read_u64(elf, at + 0x20)? as usize,
            read_u32(elf, at + 0x28)? as usize,
        ))
    };
    let mut libraries = Vec::new();
    let mut glibc = None;
    for index in 0..count {
        let (kind, offset, size, link) = section(index)?;
        if kind != SHT_DYNAMIC {
            continue;
        }
        let (_, strings_at, strings_size, _) = section(link)?;
        let strings = elf
            .get(strings_at..strings_at + strings_size)
            .ok_or("the dynamic string table is past the end of the file")?;
        for entry in (offset..offset + size).step_by(16) {
            let tag = read_u64(elf, entry)?;
            if tag == DT_NULL {
                break;
            }
            if tag == DT_NEEDED {
                libraries.push(string_at(strings, read_u64(elf, entry + 8)? as usize)?);
            }
        }
        glibc = strings
            .split(|byte| *byte == 0)
            .filter_map(glibc_version)
            .max();
    }
    Ok(Needs { libraries, glibc })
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
    let mut strings = vec![0u8];
    let mut names = Vec::new();
    for name in libraries.iter().chain(versions) {
        names.push(strings.len() as u64);
        strings.extend_from_slice(name.as_bytes());
        strings.push(0);
    }
    let mut dynamic = Vec::new();
    for name in &names[..libraries.len()] {
        dynamic.extend_from_slice(&DT_NEEDED.to_le_bytes());
        dynamic.extend_from_slice(&name.to_le_bytes());
    }
    dynamic.extend_from_slice(&[0; 16]);
    let strings_at = 64u64;
    let dynamic_at = strings_at + strings.len() as u64;
    let headers_at = dynamic_at + dynamic.len() as u64;
    let mut elf = vec![0u8; 64];
    elf[..6].copy_from_slice(b"\x7fELF\x02\x01");
    elf[0x28..0x30].copy_from_slice(&headers_at.to_le_bytes());
    elf[0x3a..0x3c].copy_from_slice(&64u16.to_le_bytes());
    elf[0x3c..0x3e].copy_from_slice(&3u16.to_le_bytes());
    elf.extend_from_slice(&strings);
    elf.extend_from_slice(&dynamic);
    let header = |kind: u32, at: u64, size: u64, link: u32| {
        let mut header = vec![0u8; 64];
        header[4..8].copy_from_slice(&kind.to_le_bytes());
        header[0x18..0x20].copy_from_slice(&at.to_le_bytes());
        header[0x20..0x28].copy_from_slice(&size.to_le_bytes());
        header[0x28..0x2c].copy_from_slice(&link.to_le_bytes());
        header
    };
    elf.extend(header(0, 0, 0, 0));
    elf.extend(header(3, strings_at, strings.len() as u64, 0));
    elf.extend(header(SHT_DYNAMIC, dynamic_at, dynamic.len() as u64, 1));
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
