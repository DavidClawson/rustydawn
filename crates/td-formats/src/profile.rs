//! INI files ("profiles"), read the way Tiberian Dawn reads its scenarios.
//!
//! This is a port of Westwood's own scanner, not a general INI parser, because its
//! quirks decide what a scenario actually says:
//!
//! - A section header must start a line; the match ignores case.
//! - A key is found by searching for its *first character, case-sensitively*, then
//!   comparing the whole key case-insensitively. The key must start a line and be
//!   followed by `=` or whitespace.
//! - The value runs from after the `=` (and any whitespace) to the next `\r`, then
//!   has spaces and tabs trimmed. With no `\r` after the `=`, the key reads as absent:
//!   the original only understands DOS line endings.
//! - There are no comments: `X=5 ; note` is the value `5 ; note`, and [`Profile::int`]
//!   reads it as 5 because `atoi` stops at the space.
//! - The text ends at the first NUL byte, as the C string did.
//!
//! port: PROFILE.CPP WWGetPrivateProfileString, WWGetPrivateProfileInt;
//! MiscAsm.cpp strtrim

/// A read-only INI document.
#[derive(Debug, Clone)]
pub struct Profile {
    text: Vec<u8>,
}

/// C's `isspace` in the "C" locale.
fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

impl Profile {
    pub fn new(bytes: &[u8]) -> Self {
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        Self {
            text: bytes[..end].to_vec(),
        }
    }

    /// The byte at `i`, or NUL past the end (the C string's terminator).
    fn at(&self, i: usize) -> u8 {
        self.text.get(i).copied().unwrap_or(0)
    }

    fn find(&self, from: usize, c: u8) -> Option<usize> {
        self.text
            .get(from..)?
            .iter()
            .position(|&b| b == c)
            .map(|p| p + from)
    }

    fn matches_ignore_case(&self, at: usize, s: &[u8]) -> bool {
        self.text
            .get(at..at + s.len())
            .is_some_and(|t| t.eq_ignore_ascii_case(s))
    }

    /// The body of a section: from its first entry to where the next section starts.
    fn section(&self, section: &str) -> Option<(usize, usize)> {
        let header = format!("[{}]", section.to_ascii_uppercase());
        let header = header.as_bytes();
        let mut work = 0;
        loop {
            work = self.find(work, b'[')?;
            let before = if work == 0 { b'\n' } else { self.at(work - 1) };
            if self.matches_ignore_case(work, header) && before == b'\n' {
                work += header.len();
                while is_space(self.at(work)) {
                    work += 1;
                }
                // An empty section steps onto the next header; back up over the blank line.
                if work > 4 && self.at(work - 1) == b'\n' && self.at(work - 3) == b'\n' {
                    work -= 2;
                }
                let mut next = self.find(work, b'[');
                let end = loop {
                    match next {
                        Some(n) if self.at(n - 1) == b'\n' => {
                            break if n >= 3 && self.at(n - 3) == b'\n' {
                                n - 2
                            } else {
                                n
                            };
                        }
                        Some(n) => next = self.find(n + 1, b'['),
                        // The original points at the last character, not past it.
                        None => break self.text.len().saturating_sub(1),
                    }
                };
                return Some((work, end));
            }
            work += 1;
        }
    }

    /// The value of `entry` in `section`, at most `max_len - 1` bytes long (the
    /// original's return buffer size). `None` means the caller's default applies:
    /// the section or key is missing, or the key has no value.
    pub fn string(&self, section: &str, entry: &str, max_len: usize) -> Option<String> {
        let (start, next) = self.section(section)?;
        let key = entry.as_bytes();
        let first = *key.first()?;
        let mut work = start;
        loop {
            work = self.find(work, first)?;
            if work >= next {
                return None;
            }
            let before = self.at(work.wrapping_sub(1));
            let after = self.at(work + key.len());
            if self.matches_ignore_case(work, key)
                && before == b'\n'
                && (after == b'=' || is_space(after))
            {
                let equals = self.find(work + key.len(), b'=')?;
                let line_end = self.find(equals, b'\r')?;
                let mut value = equals + 1;
                while is_space(self.at(value)) {
                    if value >= line_end {
                        return None;
                    }
                    value += 1;
                }
                let len = (line_end - value).min(max_len.saturating_sub(1));
                let raw = &self.text[value..value + len];
                let trimmed = trim_space_tab(raw);
                return Some(trimmed.iter().map(|&b| char::from(b)).collect());
            }
            work += 1;
        }
    }

    /// The keys of `section`, in file order, as the game's loaders iterate them.
    ///
    /// Each key is the text from the start of a line to its `=`, with spaces and
    /// tabs trimmed. Scanning stops at a line with no `=` before the next section.
    /// The original returned the keys as a NUL-separated list that callers walked
    /// until an empty string, so an empty key ends the list here too.
    ///
    /// Not ported: the original's return buffer is a few kilobytes and would truncate
    /// a very long key list; no shipped scenario comes close.
    ///
    /// port: PROFILE.CPP WWGetPrivateProfileString (entry == NULL branch)
    pub fn entries(&self, section: &str) -> Vec<String> {
        let mut keys = Vec::new();
        let Some((start, next)) = self.section(section) else {
            return keys;
        };
        let mut work = start;
        while work < next {
            let Some(equals) = self.find(work, b'=').filter(|&e| e < next) else {
                break;
            };
            let key = trim_space_tab(&self.text[work..equals]);
            if key.is_empty() {
                break;
            }
            keys.push(key.iter().map(|&b| char::from(b)).collect());
            match self.find(equals, b'\n') {
                Some(newline) => work = newline + 1,
                None => break,
            }
        }
        keys
    }

    /// An integer value, or `default`. The value is read like C's `atoi` from at most
    /// 14 characters.
    ///
    /// port: PROFILE.CPP WWGetPrivateProfileInt (15-byte buffer)
    pub fn int(&self, section: &str, entry: &str, default: i32) -> i32 {
        match self.string(section, entry, 15) {
            Some(value) => atoi(&value),
            None => default,
        }
    }

    /// Whether the section exists.
    pub fn has_section(&self, section: &str) -> bool {
        self.section(section).is_some()
    }
}

/// strtrim: removes leading and trailing spaces and tabs (only those).
fn trim_space_tab(s: &[u8]) -> &[u8] {
    let blank = |c: &u8| *c == b' ' || *c == b'\t';
    let start = s.iter().position(|c| !blank(c)).unwrap_or(s.len());
    let end = s.iter().rposition(|c| !blank(c)).map_or(start, |e| e + 1);
    &s[start..end]
}

/// The tokens C's `strtok` would return for `s`: runs of characters not in `delims`.
/// Empty fields are skipped, so `",,T01,"` yields just `"T01"`.
pub fn strtok<'a>(s: &'a str, delims: &'a str) -> impl Iterator<Item = &'a str> {
    s.split(move |c| delims.contains(c))
        .filter(|t| !t.is_empty())
}

/// C's `atoi`: optional whitespace and sign, then digits until anything else.
/// Overflow wraps (it is undefined in C; this never happens in real scenarios).
pub fn atoi(s: &str) -> i32 {
    let mut bytes = s.bytes().skip_while(|&c| is_space(c)).peekable();
    let negative = match bytes.peek() {
        Some(b'-') => {
            bytes.next();
            true
        }
        Some(b'+') => {
            bytes.next();
            false
        }
        _ => false,
    };
    let mut n: i32 = 0;
    for c in bytes.take_while(u8::is_ascii_digit) {
        n = n.wrapping_mul(10).wrapping_add(i32::from(c - b'0'));
    }
    if negative { n.wrapping_neg() } else { n }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INI: &[u8] = b"\r\n[BASIC]\r\nName=Test Mission  \r\nPlayer=GoodGuy\r\n\r\n\
[MAP]\r\nX=35\r\nY = 39 ; centre\r\nTheater=TEMPERATE\r\nEmpty=\r\nNoEquals\r\n\r\n[Other]\r\nX=1\r\n";

    #[test]
    fn reads_values_and_ints() {
        let p = Profile::new(INI);
        assert_eq!(
            p.string("basic", "Name", 128).as_deref(),
            Some("Test Mission")
        );
        assert_eq!(p.string("MAP", "Theater", 13).as_deref(), Some("TEMPERATE"));
        assert_eq!(p.int("MAP", "X", 1), 35);
        // No comment syntax: atoi stops at the space.
        assert_eq!(p.string("MAP", "Y", 128).as_deref(), Some("39 ; centre"));
        assert_eq!(p.int("MAP", "Y", 1), 39);
        // Each section is searched only up to the next one.
        assert_eq!(p.int("Other", "X", 0), 1);
        assert_eq!(p.int("BASIC", "X", -7), -7);
    }

    #[test]
    fn missing_and_empty_values_use_the_default() {
        let p = Profile::new(INI);
        assert_eq!(p.int("MAP", "Width", 62), 62);
        assert_eq!(p.int("NOPE", "X", 3), 3);
        assert_eq!(p.string("MAP", "Empty", 128), None);
    }

    #[test]
    fn key_match_quirks() {
        let p = Profile::new(INI);
        // The first character is searched case-sensitively, the rest is not.
        assert_eq!(p.string("MAP", "theater", 13), None);
        assert_eq!(p.string("MAP", "THEATER", 13).as_deref(), Some("TEMPERATE"));
        // Values are truncated to the buffer size.
        assert_eq!(p.string("MAP", "Theater", 5).as_deref(), Some("TEMP"));
    }

    #[test]
    fn unix_line_endings_read_as_missing() {
        let p = Profile::new(b"[MAP]\nX=35\n");
        assert_eq!(p.int("MAP", "X", 1), 1);
    }

    #[test]
    fn lists_section_keys_in_order() {
        let p = Profile::new(INI);
        assert_eq!(p.entries("MAP"), ["X", "Y", "Theater", "Empty"]);
        assert_eq!(p.entries("other"), ["X"]);
        assert!(p.entries("NOPE").is_empty());
        // Keys are taken verbatim up to the '=', so a cell number key stays a string
        // for the loader to atoi.
        let t = Profile::new(b"[TERRAIN]\r\n2340=T01,None\r\n 2405 = T02\r\n");
        assert_eq!(t.entries("TERRAIN"), ["2340", "2405"]);
    }

    #[test]
    fn strtok_skips_empty_fields() {
        assert_eq!(
            strtok("CR1,,2340,5", ",").collect::<Vec<_>>(),
            ["CR1", "2340", "5"]
        );
        assert_eq!(strtok(",,", ",").next(), None);
        assert_eq!(strtok("TI1\r\n", ",\n\r").collect::<Vec<_>>(), ["TI1"]);
    }

    #[test]
    fn atoi_matches_c() {
        assert_eq!(atoi("  -12abc"), -12);
        assert_eq!(atoi("+7"), 7);
        assert_eq!(atoi("x1"), 0);
        assert_eq!(atoi(""), 0);
    }
}
