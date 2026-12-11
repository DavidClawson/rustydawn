//! ZIP archives, as the Remastered Collection packs each unit's, building's
//! and effect's frames (`UNITS\MTNK.ZIP` inside a MEG): only what those
//! need, files stored or deflated, found through the central directory.

use std::io::Read;

const END_OF_DIRECTORY: u32 = 0x0605_4b50;
const DIRECTORY_ENTRY: u32 = 0x0201_4b50;
const LOCAL_HEADER: u32 = 0x0403_4b50;
const STORED: u16 = 0;
const DEFLATED: u16 = 8;

#[derive(Debug, thiserror::Error)]
pub enum ZipError {
    #[error("not a ZIP archive: {0}")]
    BadArchive(String),
    #[error("{0}: compression method {1} isn't supported")]
    Method(String, u16),
    #[error("{0}: {1}")]
    Inflate(String, std::io::Error),
}

/// A file in the archive.
#[derive(Debug, Clone)]
pub struct ZipEntry {
    pub name: String,
    method: u16,
    compressed: usize,
    size: usize,
    local: usize,
}

/// A ZIP archive held in memory.
#[derive(Debug, Clone)]
pub struct Zip {
    bytes: Vec<u8>,
    pub entries: Vec<ZipEntry>,
}

impl Zip {
    /// Reads the archive's directory.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, ZipError> {
        let bad = |why: &str| ZipError::BadArchive(why.into());
        // The end record is at least 22 bytes from the end (more with a
        // comment).
        let end = (0..=bytes.len().saturating_sub(22))
            .rev()
            .find(|&i| u32_at(&bytes, i) == Some(END_OF_DIRECTORY))
            .ok_or_else(|| bad("no end of directory"))?;
        let count = u16_at(&bytes, end + 10).ok_or_else(|| bad("short end record"))?;
        let mut at = u32_at(&bytes, end + 16).ok_or_else(|| bad("short end record"))? as usize;
        let mut entries = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            if u32_at(&bytes, at) != Some(DIRECTORY_ENTRY) {
                return Err(bad("directory entry"));
            }
            let field =
                |offset: usize| u16_at(&bytes, at + offset).ok_or_else(|| bad("short entry"));
            let word =
                |offset: usize| u32_at(&bytes, at + offset).ok_or_else(|| bad("short entry"));
            let method = field(10)?;
            let compressed = word(20)? as usize;
            let size = word(24)? as usize;
            let (name_len, extra, comment) = (
                usize::from(field(28)?),
                usize::from(field(30)?),
                usize::from(field(32)?),
            );
            let local = word(42)? as usize;
            let name = bytes
                .get(at + 46..at + 46 + name_len)
                .ok_or_else(|| bad("short name"))?;
            entries.push(ZipEntry {
                name: String::from_utf8_lossy(name).into_owned(),
                method,
                compressed,
                size,
                local,
            });
            at += 46 + name_len + extra + comment;
        }
        Ok(Self { bytes, entries })
    }

    /// The file with this name, matched without regard to case.
    pub fn find(&self, name: &str) -> Option<&ZipEntry> {
        self.entries
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
    }

    /// A file's bytes, inflated.
    pub fn read(&self, entry: &ZipEntry) -> Result<Vec<u8>, ZipError> {
        let bad = |why: &str| ZipError::BadArchive(format!("{}: {why}", entry.name));
        if u32_at(&self.bytes, entry.local) != Some(LOCAL_HEADER) {
            return Err(bad("local header"));
        }
        let name_len = u16_at(&self.bytes, entry.local + 26).ok_or_else(|| bad("short"))?;
        let extra = u16_at(&self.bytes, entry.local + 28).ok_or_else(|| bad("short"))?;
        let start = entry.local + 30 + usize::from(name_len) + usize::from(extra);
        let data = self
            .bytes
            .get(start..start + entry.compressed)
            .ok_or_else(|| bad("data past the end"))?;
        match entry.method {
            STORED => Ok(data.to_vec()),
            DEFLATED => {
                let mut out = Vec::with_capacity(entry.size);
                flate2::read::DeflateDecoder::new(data)
                    .read_to_end(&mut out)
                    .map_err(|e| ZipError::Inflate(entry.name.clone(), e))?;
                Ok(out)
            }
            other => Err(ZipError::Method(entry.name.clone(), other)),
        }
    }
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// An archive of the given files, the first stored, the rest deflated.
    fn archive(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut directory = Vec::new();
        for (i, (name, bytes)) in files.iter().enumerate() {
            let (method, data) = if i == 0 {
                (STORED, bytes.to_vec())
            } else {
                let mut e =
                    flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
                e.write_all(bytes).unwrap();
                (DEFLATED, e.finish().unwrap())
            };
            let local = out.len() as u32;
            out.extend_from_slice(&LOCAL_HEADER.to_le_bytes());
            out.extend_from_slice(&[20, 0, 0, 0]);
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&[0; 8]);
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(&data);
            directory.extend_from_slice(&DIRECTORY_ENTRY.to_le_bytes());
            directory.extend_from_slice(&[20, 0, 20, 0, 0, 0]);
            directory.extend_from_slice(&method.to_le_bytes());
            directory.extend_from_slice(&[0; 8]);
            directory.extend_from_slice(&(data.len() as u32).to_le_bytes());
            directory.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            directory.extend_from_slice(&(name.len() as u16).to_le_bytes());
            directory.extend_from_slice(&[0; 12]);
            directory.extend_from_slice(&local.to_le_bytes());
            directory.extend_from_slice(name.as_bytes());
        }
        let at = out.len() as u32;
        out.extend_from_slice(&directory);
        out.extend_from_slice(&END_OF_DIRECTORY.to_le_bytes());
        out.extend_from_slice(&[0; 4]);
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(directory.len() as u32).to_le_bytes());
        out.extend_from_slice(&at.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn stored_and_deflated_files_read_back() {
        let long = b"frame ".repeat(50);
        let zip = Zip::from_bytes(archive(&[("a.meta", b"{}"), ("A-0000.tga", &long)])).unwrap();
        assert_eq!(zip.entries.len(), 2);
        assert_eq!(zip.read(zip.find("A.META").unwrap()).unwrap(), b"{}");
        assert_eq!(zip.read(zip.find("a-0000.TGA").unwrap()).unwrap(), long);
    }
}
