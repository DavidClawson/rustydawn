//! MEG archives: Petroglyph's container, which the Remastered Collection
//! keeps its new art, sounds and settings in (`Data/*.MEG`).
//!
//! Unlike a MIX, a MEG stores its files' names. The Remaster's are format 3,
//! unencrypted:
//!
//! ```text
//! u32 0xFFFFFFFF        (0x8FFFFFFF when encrypted, which isn't supported)
//! u32 0x3F7D70A4
//! u32 data_start        where the file data begins
//! u32 name_count
//! u32 file_count
//! u32 names_size        bytes of the name table
//! name_count × { u16 length, length bytes }        names, ASCII
//! file_count × { u16 flags, u32 crc, u32 index, u32 size, u32 start, u16 name }
//! ```
//!
//! The older format 1 (no marker; the two counts, then names, then
//! `{ u32 crc, u32 index, u32 size, u32 start, u32 name }`) is read too.
//! Archives run to gigabytes, so only the index is read; the caller seeks to
//! a file's `start` for its bytes.

use std::io::{Read, Seek, SeekFrom};

const MARKER: u32 = 0xFFFF_FFFF;
const ENCRYPTED: u32 = 0x8FFF_FFFF;
const FORMAT_3: u32 = 0x3F7D_70A4;

#[derive(Debug, thiserror::Error)]
pub enum MegError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("encrypted MEG archives are not supported")]
    Encrypted,
    #[error("not a MEG archive: {0}")]
    BadHeader(String),
}

/// One file in a MEG archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MegEntry {
    /// Its path, as stored (`DATA\ART\...`, upper case, backslashes).
    pub name: String,
    /// Where its bytes start in the archive, and how many.
    pub start: u64,
    pub size: u64,
}

/// A MEG archive's index.
#[derive(Debug, Clone, Default)]
pub struct Meg {
    pub entries: Vec<MegEntry>,
}

impl Meg {
    /// Reads the index from the start of an archive.
    pub fn read_index<R: Read + Seek>(reader: &mut R) -> Result<Self, MegError> {
        reader.seek(SeekFrom::Start(0))?;
        let first = u32_of(reader)?;
        let second = u32_of(reader)?;
        let format3 = match (first, second) {
            (ENCRYPTED, _) => return Err(MegError::Encrypted),
            (MARKER, FORMAT_3) => true,
            (MARKER, other) => {
                return Err(MegError::BadHeader(format!("unknown format {other:#010x}")));
            }
            _ => false,
        };
        let (name_count, file_count) = if format3 {
            let _data_start = u32_of(reader)?;
            let names = u32_of(reader)?;
            let files = u32_of(reader)?;
            let _names_size = u32_of(reader)?;
            (names, files)
        } else {
            (first, second)
        };
        // A sanity bound: the Remaster's largest has some 12,000 files.
        if name_count > 1_000_000 || file_count > 1_000_000 {
            return Err(MegError::BadHeader(format!(
                "{name_count} names, {file_count} files"
            )));
        }
        let mut names = Vec::with_capacity(name_count as usize);
        for _ in 0..name_count {
            let length = u16_of(reader)?;
            let mut bytes = vec![0; usize::from(length)];
            reader.read_exact(&mut bytes)?;
            names.push(String::from_utf8_lossy(&bytes).into_owned());
        }
        let mut entries = Vec::with_capacity(file_count as usize);
        for _ in 0..file_count {
            let (size, start, name) = if format3 {
                let _flags = u16_of(reader)?;
                let _crc = u32_of(reader)?;
                let _index = u32_of(reader)?;
                let size = u32_of(reader)?;
                let start = u32_of(reader)?;
                (size, start, u32::from(u16_of(reader)?))
            } else {
                let _crc = u32_of(reader)?;
                let _index = u32_of(reader)?;
                let size = u32_of(reader)?;
                let start = u32_of(reader)?;
                (size, start, u32_of(reader)?)
            };
            let name = names
                .get(name as usize)
                .cloned()
                .ok_or_else(|| MegError::BadHeader(format!("name {name} of {name_count}")))?;
            entries.push(MegEntry {
                name,
                start: u64::from(start),
                size: u64::from(size),
            });
        }
        Ok(Self { entries })
    }

    /// The file with this path, matched without regard to case or to `/`
    /// against `\`.
    pub fn find(&self, path: &str) -> Option<&MegEntry> {
        let wanted = normal(path);
        self.entries.iter().find(|e| normal(&e.name) == wanted)
    }

    /// Reads a file's bytes.
    pub fn read<R: Read + Seek>(entry: &MegEntry, reader: &mut R) -> Result<Vec<u8>, MegError> {
        reader.seek(SeekFrom::Start(entry.start))?;
        let mut bytes = vec![0; entry.size as usize];
        reader.read_exact(&mut bytes)?;
        Ok(bytes)
    }
}

/// A path as compared: upper case, backslashes.
pub fn normal(path: &str) -> String {
    path.replace('/', "\\").to_ascii_uppercase()
}

fn u16_of<R: Read>(reader: &mut R) -> std::io::Result<u16> {
    let mut b = [0; 2];
    reader.read_exact(&mut b)?;
    Ok(u16::from_le_bytes(b))
}

fn u32_of<R: Read>(reader: &mut R) -> std::io::Result<u32> {
    let mut b = [0; 4];
    reader.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A format 3 archive of the given files.
    pub(crate) fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let names: Vec<u8> = files
            .iter()
            .flat_map(|(n, _)| {
                let mut v = (n.len() as u16).to_le_bytes().to_vec();
                v.extend_from_slice(n.as_bytes());
                v
            })
            .collect();
        let header = 24;
        let index = 20 * files.len();
        let data_start = header + names.len() + index;
        let mut out = Vec::new();
        for word in [
            MARKER,
            FORMAT_3,
            data_start as u32,
            files.len() as u32,
            files.len() as u32,
            names.len() as u32,
        ] {
            out.extend_from_slice(&word.to_le_bytes());
        }
        out.extend_from_slice(&names);
        let mut start = data_start;
        for (i, (_, bytes)) in files.iter().enumerate() {
            out.extend_from_slice(&0u16.to_le_bytes());
            for word in [0, i as u32, bytes.len() as u32, start as u32] {
                out.extend_from_slice(&word.to_le_bytes());
            }
            out.extend_from_slice(&(i as u16).to_le_bytes());
            start += bytes.len();
        }
        for (_, bytes) in files {
            out.extend_from_slice(bytes);
        }
        out
    }

    #[test]
    fn files_are_found_by_name_and_read() {
        let bytes = archive(&[("DATA\\A.TXT", b"first"), ("DATA\\ART\\B.DDS", b"second!")]);
        let mut reader = Cursor::new(bytes);
        let meg = Meg::read_index(&mut reader).unwrap();
        assert_eq!(meg.entries.len(), 2);
        let b = meg
            .find("data/art/b.dds")
            .expect("found, whatever the case");
        assert_eq!(Meg::read(b, &mut reader).unwrap(), b"second!");
        assert!(meg.find("DATA\\C.TXT").is_none());
    }

    #[test]
    fn encrypted_archives_are_refused() {
        let mut bytes = archive(&[("A", b"x")]);
        bytes[..4].copy_from_slice(&ENCRYPTED.to_le_bytes());
        assert!(matches!(
            Meg::read_index(&mut Cursor::new(bytes)),
            Err(MegError::Encrypted)
        ));
    }
}
