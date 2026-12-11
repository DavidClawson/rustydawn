//! The player's settings: game speed, scroll rate, the palette's
//! brightness, colour, contrast and tint, the sound and music volumes, and
//! how the music plays. Kept in `CONQUER.INI`'s `[Options]`, as the
//! original kept them.
//!
//! The original wrote brightness and contrast as it held them (64 to 192)
//! and read them back as if they were the sliders' (0 to 255), so every
//! setting but the middle one crept on each start. These are written as
//! the sliders', so they read back as they were.
//!
//! port: OPTIONS.CPP OptionsClass (Load_Settings, Save_Settings,
//! Set_Brightness, Get_Brightness, Set_Contrast, Get_Contrast,
//! Adjust_Palette); Vanilla-Conquer lib.cpp Convert_RGB_To_HSV,
//! Convert_HSV_To_RGB

use td_formats::Palette;
use td_formats::profile::Profile;

/// The settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// 0 (fastest) to 7 (slowest).
    pub game_speed: u8,
    /// 0 (fastest) to 7 (slowest).
    pub scroll_rate: u8,
    /// The visual sliders, 0 to 255, 128 as the art was made.
    pub brightness: u8,
    pub color: u8,
    pub contrast: u8,
    pub tint: u8,
    /// Sound effects and speech, 0 to 255.
    pub volume: u8,
    /// Music, 0 to 255.
    pub score_volume: u8,
    /// Play the same piece again, or one at random.
    pub repeat: bool,
    pub shuffle: bool,
    /// Kept as read, for writing back: options the game doesn't offer
    /// in its dialogs.
    pub auto_scroll: bool,
    pub death_announce: bool,
    pub free_scroll: bool,
}

impl Default for Settings {
    /// As `Load_Settings` defaults them.
    fn default() -> Self {
        Self {
            game_speed: 4,
            scroll_rate: 4,
            brightness: 0x80,
            color: 0x80,
            contrast: 0x80,
            tint: 0x80,
            volume: 0xA0,
            score_volume: 0xFF,
            repeat: false,
            shuffle: false,
            auto_scroll: true,
            death_announce: false,
            free_scroll: false,
        }
    }
}

const SECTION: &str = "Options";

impl Settings {
    /// The settings in an INI file's text, defaults for what's missing.
    ///
    /// port: OPTIONS.CPP OptionsClass::Load_Settings
    pub fn from_ini(text: &[u8]) -> Self {
        let ini = Profile::new(text);
        let d = Self::default();
        let byte =
            |key: &str, default: u8| ini.int(SECTION, key, default.into()).clamp(0, 255) as u8;
        let flag = |key: &str, default: bool| ini.int(SECTION, key, default.into()) != 0;
        Self {
            game_speed: byte("GameSpeed", d.game_speed).min(7),
            scroll_rate: byte("ScrollRate", d.scroll_rate).min(7),
            brightness: byte("Brightness", d.brightness),
            color: byte("Color", d.color),
            contrast: byte("Contrast", d.contrast),
            tint: byte("Tint", d.tint),
            volume: byte("Volume", d.volume),
            score_volume: byte("ScoreVolume", d.score_volume),
            repeat: flag("IsScoreRepeat", d.repeat),
            shuffle: flag("IsScoreShuffle", d.shuffle),
            auto_scroll: flag("AutoScroll", d.auto_scroll),
            death_announce: flag("DeathAnnounce", d.death_announce),
            free_scroll: flag("FreeScrolling", d.free_scroll),
        }
    }

    /// An INI file's text with these settings in its `[Options]`, the rest
    /// of it kept.
    ///
    /// port: OPTIONS.CPP OptionsClass::Save_Settings
    pub fn to_ini(&self, existing: &[u8]) -> Vec<u8> {
        let values = [
            ("GameSpeed", i32::from(self.game_speed)),
            ("ScrollRate", self.scroll_rate.into()),
            ("Brightness", self.brightness.into()),
            ("Volume", self.volume.into()),
            ("ScoreVolume", self.score_volume.into()),
            ("Contrast", self.contrast.into()),
            ("Color", self.color.into()),
            ("Tint", self.tint.into()),
            ("AutoScroll", self.auto_scroll.into()),
            ("IsScoreRepeat", self.repeat.into()),
            ("IsScoreShuffle", self.shuffle.into()),
            ("DeathAnnounce", self.death_announce.into()),
            ("FreeScrolling", self.free_scroll.into()),
        ];
        let text = String::from_utf8_lossy(existing);
        let mut out = String::new();
        let mut written = false;
        let mut in_options = false;
        let write = |out: &mut String| {
            out.push_str("[Options]\r\n");
            for (key, value) in values {
                out.push_str(&format!("{key}={value}\r\n"));
            }
        };
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with('[') {
                in_options = trimmed.eq_ignore_ascii_case("[Options]");
                if in_options {
                    write(&mut out);
                    written = true;
                    continue;
                }
            }
            if in_options {
                // Keys this doesn't write stay.
                let key = trimmed.split('=').next().unwrap_or("").trim();
                if trimmed.is_empty() || values.iter().any(|(k, _)| k.eq_ignore_ascii_case(key)) {
                    continue;
                }
            }
            out.push_str(line);
            out.push_str("\r\n");
        }
        if !written {
            if !out.is_empty() && !out.ends_with("\r\n\r\n") {
                out.push_str("\r\n");
            }
            write(&mut out);
        }
        out.into_bytes()
    }

    /// A palette with the visual settings applied, the last colour as it
    /// was. At the middle settings it's the palette as it was.
    ///
    /// port: OPTIONS.CPP OptionsClass::Adjust_Palette (with Brightness and
    /// Contrast as Set_Brightness and Set_Contrast keep them)
    pub fn adjust_palette(&self, palette: &Palette) -> Palette {
        let to_cardinal = |base: u32, fixed: u32| (base * fixed + 0x80) >> 8;
        let brightness = 0x40 + to_cardinal(0x80, self.brightness.into()) as i32;
        let contrast = 0x40 + to_cardinal(0x80, self.contrast.into()) as i32;
        let (color, tint) = (i32::from(self.color), i32::from(self.tint));
        let mut bytes = [0u8; 768];
        for index in 0..=255u8 {
            let [r, g, b] = palette.raw(index);
            let rgb = if index == 255 {
                [r, g, b]
            } else {
                let (h, s, v) = rgb_to_hsv(r.into(), g.into(), b.into());
                let v = ((v as i32 * brightness) / 0x80).clamp(0, 0xFF);
                let v = (((v - 0x80) * contrast) / 0x80 + 0x80).clamp(0, 0xFF);
                let s = ((s as i32 * color) / 0x80).clamp(0, 0xFF);
                let h = ((h as i32 * tint) / 0x80).clamp(0, 0xFF);
                hsv_to_rgb(h as u32, s as u32, v as u32)
            };
            bytes[usize::from(index) * 3..][..3].copy_from_slice(&rgb);
        }
        Palette::from_bytes(&bytes).expect("768 bytes")
    }

    /// Whether the visual settings leave the palette as it is.
    pub fn palette_unchanged(&self) -> bool {
        [self.brightness, self.color, self.contrast, self.tint] == [0x80; 4]
    }
}

fn divide_with_round(n: u32, d: u32) -> u32 {
    (n + d / 2).checked_div(d).unwrap_or(0)
}

/// A 6-bit colour as hue, saturation and value, each 0 to 255.
fn rgb_to_hsv(r: u32, g: u32, b: u32) -> (u32, u32, u32) {
    let red = divide_with_round(255 * r, 63);
    let green = divide_with_round(255 * g, 63);
    let blue = divide_with_round(255 * b, 63);
    let v = red.max(green).max(blue);
    let white = red.min(green).min(blue);
    let s = if v != 0 {
        divide_with_round((v - white) * 255, v)
    } else {
        0
    };
    let mut h = 0;
    if s != 0 {
        let tmp = v - white;
        let r1 = divide_with_round((v - red) * 255, tmp);
        let g1 = divide_with_round((v - green) * 255, tmp);
        let b1 = divide_with_round((v - blue) * 255, tmp);
        // Which of the colour hexagon's six sides it's on.
        let t = if v == red {
            if white == green {
                5 * 255 + b1
            } else {
                255 - g1
            }
        } else if v == green {
            if white == blue {
                255 + r1
            } else {
                3 * 255 - b1
            }
        } else if white == red {
            3 * 255 + g1
        } else {
            5 * 255 - r1
        };
        h = divide_with_round(t, 6);
    }
    (h, s, v)
}

/// Hue, saturation and value back to a 6-bit colour.
fn hsv_to_rgb(h: u32, s: u32, v: u32) -> [u8; 3] {
    let h = h * 6;
    let f = h % 255;
    let mut values = [0u32; 7];
    values[1] = v;
    values[2] = v;
    let tmp = divide_with_round(s * f, 255);
    values[3] = divide_with_round(v * (255 - tmp), 255);
    values[4] = divide_with_round(v * (255 - s), 255);
    values[5] = values[4];
    let tmp = 255 - divide_with_round(s * (255 - f), 255);
    values[6] = divide_with_round(v * tmp, 255);
    let mut i = (h / 255) as usize;
    let next = |i: &mut usize| {
        *i = if *i > 4 { *i - 4 } else { *i + 2 };
        divide_with_round(63 * values[*i], 255) as u8
    };
    let r = next(&mut i);
    let b = next(&mut i);
    let g = next(&mut i);
    [r, g, b]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_read_back_as_written_and_the_rest_of_the_file_stays() {
        let existing =
            b"[Intro]\r\nPlayIntro=No\r\n\r\n[Options]\r\nGameSpeed=2\r\nTrueNames=x\r\n";
        let read = Settings::from_ini(existing);
        assert_eq!(read.game_speed, 2);
        assert_eq!(read.volume, 0xA0);
        let changed = Settings {
            brightness: 200,
            volume: 7,
            shuffle: true,
            ..read
        };
        let text = changed.to_ini(existing);
        assert_eq!(Settings::from_ini(&text), changed);
        let text = String::from_utf8(text).unwrap();
        assert!(text.contains("PlayIntro=No"));
        assert!(text.contains("TrueNames=x"));
        assert_eq!(text.matches("[Options]").count(), 1);
        assert_eq!(text.matches("GameSpeed").count(), 1);
        let fresh = String::from_utf8(Settings::default().to_ini(b"")).unwrap();
        assert!(fresh.starts_with("[Options]\r\nGameSpeed=4\r\n"));
    }

    #[test]
    fn the_middle_settings_leave_the_palette_nearly_alone() {
        let mut bytes = [0u8; 768];
        for (i, b) in bytes.iter_mut().enumerate() {
            *b = ((i * 37) % 64) as u8;
        }
        let palette = Palette::from_bytes(&bytes).unwrap();
        let same = Settings::default().adjust_palette(&palette);
        // The HSV round trip rounds, by a step at most.
        for i in 0..=255 {
            let (a, b) = (palette.raw(i), same.raw(i));
            for c in 0..3 {
                assert!(a[c].abs_diff(b[c]) <= 1, "colour {i}: {a:?} became {b:?}");
            }
        }
        let darker = Settings {
            brightness: 0,
            ..Settings::default()
        }
        .adjust_palette(&palette);
        let sum = |p: &Palette| {
            (0..=254)
                .map(|i| p.raw(i).iter().map(|&c| u32::from(c)).sum::<u32>())
                .sum::<u32>()
        };
        assert!(sum(&darker) < sum(&palette) * 6 / 10);
    }
}
