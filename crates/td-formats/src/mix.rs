//! MIX archives: Westwood's container for nearly every game file.
//!
//! Layout (Tiberian Dawn, "classic"):
//!
//! ```text
//! i16 count            number of files
//! u32 data_size        size of the data section
//! count × { u32 id, u32 offset, u32 size }   index, sorted by id compared as signed i32
//! data_size bytes      file data; offsets are relative to the start of this section
//! ```
//!
//! Files are found by [`filename_id`](crate::crc::filename_id), not by name. Names are
//! not stored, so listing an archive yields ids, and names must come from elsewhere.
//!
//! The later "extended" layout (Red Alert, and some Remastered files) starts with a zero
//! `u16` and a flags `u16` (bit 0: a SHA-1 digest follows the data, bit 1: the index is
//! encrypted) before the classic header. The unencrypted variant is accepted; the
//! encrypted one is reported as [`MixError::Encrypted`].
//!
//! port: MIXFILE.H / MIXFILE.CPP (MixFileClass, compfunc, Offset)

use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use crate::crc::filename_id;

/// Size of one index record: id, offset, size.
const ENTRY_SIZE: u64 = 12;
const FLAG_CHECKSUM: u16 = 0x0001;
const FLAG_ENCRYPTED: u16 = 0x0002;

#[derive(Debug, thiserror::Error)]
pub enum MixError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("encrypted MIX indexes (Red Alert style) are not supported")]
    Encrypted,
    #[error("not a MIX archive: {0}")]
    BadHeader(String),
    #[error("entry {id:#010x} (offset {offset}, size {size}) lies outside the data section")]
    EntryOutOfBounds { id: u32, offset: u32, size: u32 },
    #[error("two files share id {0:#010x}")]
    DuplicateId(u32),
    #[error("a MIX archive holds at most {} files", i16::MAX)]
    TooManyFiles,
}

/// One file in an archive's index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MixEntry {
    /// The filename hash; see [`filename_id`].
    pub id: u32,
    /// Offset from the start of the data section.
    pub offset: u32,
    pub size: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixFormat {
    /// Tiberian Dawn's original layout.
    Classic,
    /// The later layout with a flags word. `checksum` means a SHA-1 digest follows the data.
    Extended { checksum: bool },
}

/// A parsed MIX header and index. Holds no file data.
#[derive(Debug, Clone)]
pub struct MixIndex {
    format: MixFormat,
    /// Sorted by id compared as `i32`, as the original's `bsearch` requires.
    entries: Vec<MixEntry>,
    data_start: u64,
    data_size: u32,
}

impl MixIndex {
    /// Reads the header and index from the start of `reader`.
    pub fn read_from<R: Read>(reader: &mut R) -> Result<Self, MixError> {
        let first = read_u16(reader)?;
        let (format, count, header_len) = if first == 0 {
            let flags = read_u16(reader)?;
            if flags & FLAG_ENCRYPTED != 0 {
                return Err(MixError::Encrypted);
            }
            if flags & !(FLAG_CHECKSUM | FLAG_ENCRYPTED) != 0 {
                return Err(MixError::BadHeader(format!("unknown flags {flags:#06x}")));
            }
            let count = read_u16(reader)?;
            let format = MixFormat::Extended {
                checksum: flags & FLAG_CHECKSUM != 0,
            };
            (format, count, 4 + 6)
        } else {
            (MixFormat::Classic, first, 6)
        };
        // The original reads the count as a signed `short`.
        if count > i16::MAX as u16 {
            return Err(MixError::BadHeader(format!(
                "file count {count} is negative as a short"
            )));
        }
        let data_size = read_u32(reader)?;

        let mut raw = vec![0u8; count as usize * ENTRY_SIZE as usize];
        reader.read_exact(&mut raw)?;
        let (records, _) = raw.as_chunks::<{ ENTRY_SIZE as usize }>();
        let mut entries: Vec<MixEntry> = records
            .iter()
            .map(|r| MixEntry {
                id: u32::from_le_bytes([r[0], r[1], r[2], r[3]]),
                offset: u32::from_le_bytes([r[4], r[5], r[6], r[7]]),
                size: u32::from_le_bytes([r[8], r[9], r[10], r[11]]),
            })
            .collect();

        for e in &entries {
            if u64::from(e.offset) + u64::from(e.size) > u64::from(data_size) {
                return Err(MixError::EntryOutOfBounds {
                    id: e.id,
                    offset: e.offset,
                    size: e.size,
                });
            }
        }
        // Archives are written sorted; sorting again costs nothing and makes lookup
        // robust to a hand-made archive that isn't.
        entries.sort_by_key(|e| e.id as i32);

        Ok(Self {
            format,
            entries,
            data_start: header_len + u64::from(count) * ENTRY_SIZE,
            data_size,
        })
    }

    /// Finds an entry by id with the original's signed comparison.
    pub fn find(&self, id: u32) -> Option<&MixEntry> {
        self.entries
            .binary_search_by_key(&(id as i32), |e| e.id as i32)
            .ok()
            .map(|i| &self.entries[i])
    }

    /// Finds an entry by filename (case-insensitive).
    pub fn find_name(&self, name: &str) -> Option<&MixEntry> {
        self.find(filename_id(name))
    }

    /// All entries, in lookup (signed id) order.
    pub fn entries(&self) -> &[MixEntry] {
        &self.entries
    }

    pub fn format(&self) -> MixFormat {
        self.format
    }

    /// Byte offset of the data section from the start of the archive.
    pub fn data_start(&self) -> u64 {
        self.data_start
    }

    pub fn data_size(&self) -> u32 {
        self.data_size
    }
}

/// A MIX archive over any seekable source: a file on disk, or bytes in memory (MIX
/// archives can be nested inside other MIX archives).
#[derive(Debug)]
pub struct MixArchive<S> {
    index: MixIndex,
    source: S,
}

impl MixArchive<BufReader<File>> {
    /// Opens an archive on disk. Only the index is read now; file data is read on demand,
    /// so opening a large archive (MOVIES.MIX is hundreds of megabytes) is cheap.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, MixError> {
        Self::new(BufReader::new(File::open(path)?))
    }
}

impl MixArchive<Cursor<Vec<u8>>> {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, MixError> {
        Self::new(Cursor::new(bytes))
    }
}

impl<S: Read + Seek> MixArchive<S> {
    pub fn new(mut source: S) -> Result<Self, MixError> {
        source.seek(SeekFrom::Start(0))?;
        let index = MixIndex::read_from(&mut source)?;
        let len = source.seek(SeekFrom::End(0))?;
        let data_end = index.data_start + u64::from(index.data_size);
        if data_end > len {
            return Err(MixError::BadHeader(format!(
                "index says data ends at byte {data_end}, but the archive is {len} bytes"
            )));
        }
        Ok(Self { index, source })
    }

    pub fn index(&self) -> &MixIndex {
        &self.index
    }

    /// Reads one entry's bytes.
    pub fn read_entry(&mut self, entry: &MixEntry) -> Result<Vec<u8>, MixError> {
        self.source.seek(SeekFrom::Start(
            self.index.data_start + u64::from(entry.offset),
        ))?;
        let mut bytes = vec![0u8; entry.size as usize];
        self.source.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    /// Reads a file by name. `Ok(None)` if the archive doesn't hold it.
    pub fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>, MixError> {
        match self.index.find_name(name).copied() {
            Some(entry) => self.read_entry(&entry).map(Some),
            None => Ok(None),
        }
    }

    /// Reads a file by id. `Ok(None)` if the archive doesn't hold it.
    pub fn read_id(&mut self, id: u32) -> Result<Option<Vec<u8>>, MixError> {
        match self.index.find(id).copied() {
            Some(entry) => self.read_entry(&entry).map(Some),
            None => Ok(None),
        }
    }
}

/// Builds a classic (Tiberian Dawn) MIX archive. Used by tests and, later, by tools
/// such as the mission editor. Data is stored in the order given; the index is sorted.
pub fn write_mix(files: &[(&str, &[u8])]) -> Result<Vec<u8>, MixError> {
    if files.len() > i16::MAX as usize {
        return Err(MixError::TooManyFiles);
    }
    let mut entries = Vec::with_capacity(files.len());
    let mut offset: u32 = 0;
    for (name, bytes) in files {
        let size = u32::try_from(bytes.len()).map_err(|_| MixError::TooManyFiles)?;
        entries.push(MixEntry {
            id: filename_id(name),
            offset,
            size,
        });
        offset = offset.checked_add(size).ok_or(MixError::TooManyFiles)?;
    }
    entries.sort_by_key(|e| e.id as i32);
    if let Some(pair) = entries.windows(2).find(|w| w[0].id == w[1].id) {
        return Err(MixError::DuplicateId(pair[0].id));
    }

    let mut out = Vec::with_capacity(6 + entries.len() * 12 + offset as usize);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&offset.to_le_bytes());
    for e in &entries {
        out.extend_from_slice(&e.id.to_le_bytes());
        out.extend_from_slice(&e.offset.to_le_bytes());
        out.extend_from_slice(&e.size.to_le_bytes());
    }
    for (_, bytes) in files {
        out.extend_from_slice(bytes);
    }
    Ok(out)
}

fn read_u16<R: Read>(r: &mut R) -> Result<u16, MixError> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(u16::from_le_bytes(b))
}

fn read_u32<R: Read>(r: &mut R) -> Result<u32, MixError> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<u8> {
        write_mix(&[
            ("CONQUER.ENG", b"strings"),
            ("e1.shp", b"infantry"),
            ("TEMPERAT.PAL", &[7u8; 768]),
            ("empty.ini", b""),
        ])
        .unwrap()
    }

    #[test]
    fn round_trips_files_by_name_in_any_case() {
        let mut mix = MixArchive::from_bytes(sample()).unwrap();
        assert_eq!(mix.index().format(), MixFormat::Classic);
        assert_eq!(mix.index().entries().len(), 4);
        assert_eq!(mix.read("conquer.eng").unwrap().unwrap(), b"strings");
        assert_eq!(mix.read("E1.SHP").unwrap().unwrap(), b"infantry");
        assert_eq!(mix.read("temperat.pal").unwrap().unwrap(), vec![7u8; 768]);
        assert_eq!(mix.read("EMPTY.INI").unwrap().unwrap(), b"");
        assert!(mix.read("MISSING.SHP").unwrap().is_none());
    }

    #[test]
    fn index_is_sorted_by_signed_id() {
        // These two names hash to either side of the sign bit, so signed and unsigned
        // orders disagree. The lookup must use signed order, as the original does.
        let names = ["A", "\u{7f}\u{7f}\u{7f}\u{ff}"];
        let ids: Vec<u32> = names.iter().map(|n| filename_id(n)).collect();
        assert!(ids.iter().any(|&id| (id as i32) < 0));
        let bytes = write_mix(&[(names[0], b"one"), (names[1], b"two")]).unwrap();
        let mut mix = MixArchive::from_bytes(bytes).unwrap();
        let order: Vec<i32> = mix.index().entries().iter().map(|e| e.id as i32).collect();
        assert!(order.is_sorted());
        assert_eq!(mix.read_id(ids[0]).unwrap().unwrap(), b"one");
        assert_eq!(mix.read_id(ids[1]).unwrap().unwrap(), b"two");
    }

    #[test]
    fn reads_the_unencrypted_extended_layout() {
        let classic = sample();
        let mut extended = vec![0, 0, FLAG_CHECKSUM as u8, 0];
        extended.extend_from_slice(&classic);
        extended.extend_from_slice(&[0u8; 20]); // the SHA-1 digest after the data
        let mut mix = MixArchive::from_bytes(extended).unwrap();
        assert_eq!(mix.index().format(), MixFormat::Extended { checksum: true });
        assert_eq!(mix.read("E1.SHP").unwrap().unwrap(), b"infantry");
    }

    #[test]
    fn rejects_encrypted_and_damaged_archives() {
        let mut encrypted = vec![0, 0, FLAG_ENCRYPTED as u8, 0];
        encrypted.extend_from_slice(&sample());
        assert!(matches!(
            MixArchive::from_bytes(encrypted),
            Err(MixError::Encrypted)
        ));

        let mut truncated = sample();
        truncated.pop();
        assert!(matches!(
            MixArchive::from_bytes(truncated),
            Err(MixError::BadHeader(_))
        ));

        let mut bad_entry = sample();
        bad_entry[6 + 8..6 + 12].copy_from_slice(&u32::MAX.to_le_bytes()); // first entry's size
        assert!(matches!(
            MixArchive::from_bytes(bad_entry),
            Err(MixError::EntryOutOfBounds { .. })
        ));

        assert!(MixArchive::from_bytes(vec![1, 0]).is_err());
    }

    #[test]
    fn refuses_to_write_colliding_names() {
        let err = write_mix(&[("a.shp", b""), ("A.SHP", b"")]).unwrap_err();
        assert!(matches!(err, MixError::DuplicateId(_)));
    }
}
