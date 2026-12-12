//! An INI file that can be changed and written back, for the map editor.
//!
//! [`Profile`](crate::Profile) reads INI files as the original does, quirks
//! and all, but can't change them. This keeps the whole file, line by line:
//! what isn't changed is written back as it was, in its order, so a scenario
//! opened and saved is the same file. It's written with DOS line endings,
//! which the original needs to read any value at all.
//!
//! Section and key names match whatever their case, as in the original.

/// One line of the file, without its line ending. `text` is the line as it
/// stands, each byte a character (Latin-1), so nothing is lost.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Line {
    /// `[Name]`
    Section { name: String, text: String },
    /// `Key=Value`
    Entry {
        key: String,
        value: String,
        text: String,
    },
    /// Anything else: blank lines, notes.
    Other(String),
}

impl Line {
    fn parse(text: String) -> Self {
        if let Some(rest) = text.strip_prefix('[')
            && let Some(end) = rest.find(']')
        {
            return Line::Section {
                name: rest[..end].to_string(),
                text,
            };
        }
        match text.split_once('=') {
            Some((key, value)) if !key.trim().is_empty() => Line::Entry {
                key: key.trim().to_string(),
                value: value.trim_matches([' ', '\t']).to_string(),
                text,
            },
            _ => Line::Other(text),
        }
    }

    fn entry(key: &str, value: &str) -> Self {
        Line::Entry {
            key: key.to_string(),
            value: value.to_string(),
            text: format!("{key}={value}"),
        }
    }

    fn text(&self) -> &str {
        match self {
            Line::Section { text, .. } | Line::Entry { text, .. } | Line::Other(text) => text,
        }
    }
}

/// An INI file as a list of lines.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct IniDoc {
    lines: Vec<Line>,
    /// The file's last line has no line ending.
    unended: bool,
}

impl IniDoc {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn parse(bytes: &[u8]) -> Self {
        let text: String = bytes.iter().map(|&b| char::from(b)).collect();
        let mut lines: Vec<Line> = text
            .split('\n')
            .map(|l| Line::parse(l.strip_suffix('\r').unwrap_or(l).to_string()))
            .collect();
        // A file that ends with a line ending has nothing after it.
        let unended = match lines.last() {
            Some(Line::Other(last)) if last.is_empty() => {
                lines.pop();
                false
            }
            _ => true,
        };
        Self { lines, unended }
    }

    /// The file, with DOS line endings.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        for (i, line) in self.lines.iter().enumerate() {
            out.extend(line.text().chars().map(|c| u8::try_from(c).unwrap_or(b'?')));
            if i + 1 < self.lines.len() || !self.unended {
                out.extend(b"\r\n");
            }
        }
        out
    }

    /// The lines of a section, after its header, up to the next header.
    fn section_range(&self, section: &str) -> Option<(usize, usize)> {
        let start = self.lines.iter().position(
            |l| matches!(l, Line::Section { name, .. } if name.eq_ignore_ascii_case(section)),
        )? + 1;
        let end = self.lines[start..]
            .iter()
            .position(|l| matches!(l, Line::Section { .. }))
            .map_or(self.lines.len(), |n| start + n);
        Some((start, end))
    }

    /// The sections' names, in order.
    pub fn sections(&self) -> Vec<&str> {
        self.lines
            .iter()
            .filter_map(|l| match l {
                Line::Section { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect()
    }

    /// A section's keys and values, in order.
    pub fn entries(&self, section: &str) -> Vec<(&str, &str)> {
        let Some((start, end)) = self.section_range(section) else {
            return Vec::new();
        };
        self.lines[start..end]
            .iter()
            .filter_map(|l| match l {
                Line::Entry { key, value, .. } => Some((key.as_str(), value.as_str())),
                _ => None,
            })
            .collect()
    }

    pub fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.entries(section)
            .into_iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v)
    }

    /// Sets a value: in place if the key is there, or else after the
    /// section's last entry; a missing section is added at the end.
    pub fn set(&mut self, section: &str, key: &str, value: &str) {
        let Some((start, end)) = self.section_range(section) else {
            if !self.lines.is_empty()
                && !matches!(self.lines.last(), Some(Line::Other(l)) if l.is_empty())
            {
                self.lines.push(Line::Other(String::new()));
            }
            self.lines.push(Line::Section {
                name: section.to_string(),
                text: format!("[{section}]"),
            });
            self.lines.push(Line::entry(key, value));
            self.unended = false;
            return;
        };
        let mut after = start;
        for (i, line) in self.lines[start..end].iter_mut().enumerate() {
            if let Line::Entry { key: k, .. } = line {
                if k.eq_ignore_ascii_case(key) {
                    *line = Line::entry(&k.clone(), value);
                    return;
                }
                after = start + i + 1;
            }
        }
        self.lines.insert(after, Line::entry(key, value));
        self.unended = false;
    }

    /// Gives an entry another key, where it is. Returns whether it was
    /// there.
    pub fn rename(&mut self, section: &str, key: &str, new: &str) -> bool {
        let Some((start, end)) = self.section_range(section) else {
            return false;
        };
        for line in &mut self.lines[start..end] {
            if let Line::Entry { key: k, value, .. } = line
                && k.eq_ignore_ascii_case(key)
            {
                *line = Line::entry(new, &value.clone());
                return true;
            }
        }
        false
    }

    /// Takes a key out of a section. Returns whether it was there.
    pub fn remove(&mut self, section: &str, key: &str) -> bool {
        let Some((start, end)) = self.section_range(section) else {
            return false;
        };
        let found = (start..end).find(
            |&i| matches!(&self.lines[i], Line::Entry { key: k, .. } if k.eq_ignore_ascii_case(key)),
        );
        match found {
            Some(i) => {
                self.lines.remove(i);
                true
            }
            None => false,
        }
    }

    /// Replaces all of a section's entries (its header and notes stay); a
    /// missing section is added if there are any to put in it.
    pub fn set_entries(&mut self, section: &str, entries: &[(String, String)]) {
        match self.section_range(section) {
            Some((start, end)) => {
                let kept: Vec<Line> = self.lines[start..end]
                    .iter()
                    .filter(|l| !matches!(l, Line::Entry { .. }))
                    .cloned()
                    .collect();
                let lines = entries
                    .iter()
                    .map(|(k, v)| Line::entry(k, v))
                    .chain(kept)
                    .collect::<Vec<_>>();
                self.lines.splice(start..end, lines);
                self.unended = false;
            }
            None => {
                for (k, v) in entries {
                    self.set(section, k, v);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &[u8] =
        b"; a map\r\n[Basic]\r\nName=The First\r\nPlayer = GoodGuy\r\n\r\n[MAP]\r\nX=1\r\n\r\n";

    #[test]
    fn unchanged_files_are_written_back_as_they_were() {
        for file in [FILE, b"", b"[A]\r\nb=1", b"\xe9=\xff\r\n\r\n\r\n"] {
            assert_eq!(IniDoc::parse(file).to_bytes(), file);
        }
        // The original can't read a value without a DOS line ending.
        assert_eq!(
            IniDoc::parse(b"[A]\nb=1\n").to_bytes(),
            b"[A]\r\nb=1\r\n".to_vec()
        );
    }

    #[test]
    fn values_change_in_place_and_new_ones_follow_the_last() {
        let mut ini = IniDoc::parse(FILE);
        assert_eq!(ini.get("basic", "player"), Some("GoodGuy"));
        ini.set("Basic", "PLAYER", "BadGuy");
        ini.set("Basic", "Theme", "AOI");
        ini.set("Map", "Y", "2");
        ini.set("Waypoints", "0", "1300");
        assert_eq!(
            String::from_utf8(ini.to_bytes()).unwrap(),
            "; a map\r\n[Basic]\r\nName=The First\r\nPlayer=BadGuy\r\nTheme=AOI\r\n\r\n[MAP]\r\n\
             X=1\r\nY=2\r\n\r\n[Waypoints]\r\n0=1300\r\n"
        );
    }

    #[test]
    fn entries_can_be_taken_out_or_replaced() {
        let mut ini = IniDoc::parse(FILE);
        assert!(ini.remove("Basic", "Name"));
        assert!(!ini.remove("Basic", "Name"));
        assert!(!ini.remove("Nowhere", "Name"));
        ini.set_entries("Map", &[("W".into(), "3".into()), ("H".into(), "4".into())]);
        assert_eq!(ini.entries("Map"), [("W", "3"), ("H", "4")]);
        ini.set_entries("Units", &[]);
        assert_eq!(ini.sections(), ["Basic", "MAP"]);
    }

    #[test]
    fn a_renamed_entry_keeps_its_place_and_value() {
        let mut ini = IniDoc::parse(FILE);
        assert!(ini.rename("Basic", "name", "Title"));
        assert!(!ini.rename("Basic", "Name", "Title"));
        assert!(!ini.rename("Nowhere", "Name", "Title"));
        assert_eq!(ini.get("Basic", "Title"), Some("The First"));
        assert_eq!(ini.entries("Basic")[0].0, "Title");
    }

    #[test]
    fn the_original_reader_reads_what_is_written() {
        let mut ini = IniDoc::new();
        ini.set("Basic", "Name", "New");
        ini.set("Map", "Width", "40");
        let profile = crate::Profile::new(&ini.to_bytes());
        assert_eq!(profile.string("BASIC", "Name", 40).as_deref(), Some("New"));
        assert_eq!(profile.int("MAP", "Width", 0), 40);
    }
}
