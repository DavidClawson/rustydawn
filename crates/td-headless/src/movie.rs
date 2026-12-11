//! `td-headless vqa`: decodes a movie as the game shows it, saving frames
//! and the sound track.

use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result};
use td_assets::GameData;
use td_assets::movie::{MovieScreen, load};

/// Decodes the movie `name` (e.g. `GDI1`), printing its header, saving the
/// frames numbered in `at` as OUT-FRAME.png and the sound as `wav`.
pub fn vqa(
    data: &mut GameData,
    name: &str,
    out: &Path,
    at: &[usize],
    wav: Option<&Path>,
) -> Result<()> {
    let name = name.trim_end_matches(".VQA").trim_end_matches(".vqa");
    let vqa = load(data, name)?.with_context(|| format!("no movie {name}.VQA"))?;
    let h = vqa.header;
    println!(
        "# {name}: {}x{}, {} frames at {} a second, sound {} Hz, {} channel(s), {} bits",
        h.width, h.height, h.frames, h.frame_rate, h.sample_rate, h.channels, h.bits
    );
    let audio = vqa.audio();
    let channels = usize::from(h.channels.max(1));
    if h.sample_rate > 0 {
        println!(
            "# sound: {} samples, {:.2} s; pictures {:.2} s",
            audio.len() / channels,
            (audio.len() / channels) as f64 / f64::from(h.sample_rate),
            f64::from(h.frames) / f64::from(h.frame_rate.max(1))
        );
    }
    if let Some(wav) = wav {
        write_wav(wav, &audio, u32::from(h.sample_rate), channels as u16)?;
        println!("# {}", wav.display());
    }
    let mut screen = MovieScreen::new(&vqa);
    let start = Instant::now();
    let mut frame = 0;
    while screen.advance(&vqa)? {
        if at.contains(&frame) {
            let path = out.with_file_name(format!(
                "{}-{frame:04}.png",
                out.file_stem().unwrap_or_default().to_string_lossy()
            ));
            let rgba = screen.palette().to_rgba(screen.screen(), false);
            crate::shapes::write_png(&path, 640, 400, &rgba)?;
            println!("# {}: frame {frame}", path.display());
        }
        frame += 1;
    }
    println!("# decoded {frame} frames in {:.2?}", start.elapsed());
    Ok(())
}

/// A 16-bit PCM WAV file.
fn write_wav(path: &Path, samples: &[i16], rate: u32, channels: u16) -> Result<()> {
    let bytes = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
    out.extend_from_slice(&(channels * 2).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&bytes.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    std::fs::write(path, out).with_context(|| format!("writing {}", path.display()))
}
