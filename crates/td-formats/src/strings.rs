//! String tables (`CONQUER.ENG` and the other languages): a u16 offset per
//! string, from the start of the file, then the strings, each ending in a
//! zero byte. The first offset also tells how many there are.
//!
//! port: WIN32LIB Extract_String, CONQUER.CPP Text_String

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StringTable {
    bytes: Vec<u8>,
    count: usize,
}

impl StringTable {
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        let first = bytes
            .get(..2)
            .map_or(0, |b| usize::from(u16::from_le_bytes([b[0], b[1]])));
        let count = (first / 2).min(bytes.len() / 2);
        Self { bytes, count }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// String `index`, without its zero byte; empty if there's no such
    /// string. The bytes are the game's own character set, which matches
    /// ASCII for English.
    pub fn get(&self, index: usize) -> &[u8] {
        if index >= self.count {
            return &[];
        }
        let at = index * 2;
        let start = usize::from(u16::from_le_bytes([self.bytes[at], self.bytes[at + 1]]));
        let rest = self.bytes.get(start..).unwrap_or(&[]);
        let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
        &rest[..end]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_strings_by_number() {
        let table = StringTable::from_bytes(b"\x04\x00\x05\x00\x00Yes\x00".to_vec());
        assert_eq!(table.len(), 2);
        assert_eq!(table.get(0), b"");
        assert_eq!(table.get(1), b"Yes");
        assert_eq!(table.get(2), b"");
    }
}
