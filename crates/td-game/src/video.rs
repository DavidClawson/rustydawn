//! Recording a video (`--video FILE.mp4`), from `--frames-from` to
//! `--frames-to`: 60 pictures a second at the game's speed, gliding between
//! ticks as in play, with the sound as it's heard from the view, and no
//! music. ffmpeg, which has to be installed, puts it together.
//!
//! The game's clock is driven from here: it moves on a sixtieth of a second
//! for each picture and stands still until that picture is taken, so a slow
//! computer makes the same video. `--video-path` moves the camera.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::time::TimeUpdateStrategy;
use td_assets::audio::OUTPUT_RATE;
use td_assets::scenario_map::CELL_PIXELS;

use crate::ending::Ending;
use crate::live::Game;
use crate::map_camera::{MapCamera, MapSize};
use crate::render::world_at;
use crate::sound::SharedMixer;

pub const WIDTH: u32 = 1920;
pub const HEIGHT: u32 = 1080;
const RATE: u32 = 60;
/// The game runs this much in a frame before the recording (three ticks),
/// and a tick at a time for the last of it.
const HURRY: Duration = Duration::from_millis(200);
const STEADY: u32 = 90;

/// Where the camera is at a tick: a cell, which may be part way over.
pub type Stop = (u32, Vec2);

/// `TICK:X,Y` stops with spaces between them.
pub fn parse_path(text: &str) -> Result<Vec<Stop>, String> {
    let mut stops: Vec<Stop> = Vec::new();
    for stop in text.split_whitespace() {
        let wrong = || format!("{stop}: expected TICK:X,Y");
        let (tick, at) = stop.split_once(':').ok_or_else(wrong)?;
        let (x, y) = at.split_once(',').ok_or_else(wrong)?;
        let tick = tick.parse().map_err(|_| wrong())?;
        if stops.last().is_some_and(|last| last.0 >= tick) {
            return Err(format!("{stop}: the ticks have to go up"));
        }
        let number = |n: &str| n.parse::<f32>().map_err(|_| wrong());
        stops.push((tick, Vec2::new(number(x)?, number(y)?)));
    }
    Ok(stops)
}

/// The camera's cell at a time in ticks, easing from stop to stop.
fn along(stops: &[Stop], at: f32) -> Option<Vec2> {
    let next = stops.iter().position(|s| s.0 as f32 > at);
    match next {
        Some(0) => Some(stops[0].1),
        None => stops.last().map(|s| s.1),
        Some(i) => {
            let (a, b) = (stops[i - 1], stops[i]);
            let t = (at - a.0 as f32) / (b.0 - a.0) as f32;
            Some(a.1.lerp(b.1, t * t * (3.0 - 2.0 * t)))
        }
    }
}

pub struct VideoPlugin {
    pub file: PathBuf,
    pub from: u32,
    pub to: u32,
    pub path: Vec<Stop>,
}

impl Plugin for VideoPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Video {
            file: self.file.clone(),
            from: self.from,
            to: self.to,
            path: self.path.clone(),
            output: default(),
            waiting: false,
            frames: 0,
            sound_frames: 0,
        })
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
        .add_systems(Startup, open_sidebar)
        .add_systems(
            Update,
            look.after(crate::live::LiveSet)
                .before(crate::map_camera::clamp),
        )
        // After the tick's sounds have gone to the mixer.
        .add_systems(Last, record);
    }
}

#[derive(Resource)]
struct Video {
    file: PathBuf,
    from: u32,
    to: u32,
    path: Vec<Stop>,
    output: Arc<Mutex<Output>>,
    /// A picture is being taken.
    waiting: bool,
    frames: u64,
    sound_frames: u64,
}

/// What's written to, from the recording and from the pictures as they come.
#[derive(Default)]
struct Output {
    ffmpeg: Option<Child>,
    sound: Option<BufWriter<File>>,
    size: Option<UVec2>,
    taken: u64,
    failed: Option<String>,
}

fn beside(file: &Path, extension: &str) -> PathBuf {
    file.with_extension(extension)
}

impl Output {
    /// A picture: the first one starts ffmpeg, since it has the size.
    fn picture(&mut self, image: &Image, file: &Path) -> Result<(), String> {
        let picture = image.clone().try_into_dynamic();
        let picture = picture.map_err(|e| e.to_string())?.into_rgb8();
        let size = UVec2::new(picture.width(), picture.height());
        if *self.size.get_or_insert(size) != size {
            return Err("the window changed size".into());
        }
        if self.ffmpeg.is_none() {
            let child = Command::new("ffmpeg")
                .args(["-y", "-loglevel", "error", "-f", "rawvideo"])
                .args(["-pix_fmt", "rgb24", "-s", &format!("{}x{}", size.x, size.y)])
                .args(["-r", &RATE.to_string(), "-i", "-"])
                .args(["-vf", "scale=out_color_matrix=bt709:out_range=tv"])
                .args(["-c:v", "libx264", "-preset", "medium", "-crf", "14"])
                .args(["-pix_fmt", "yuv420p", "-colorspace", "bt709"])
                .args(["-color_primaries", "bt709", "-color_trc", "bt709"])
                .arg(beside(file, "pictures.mp4"))
                .stdin(Stdio::piped())
                .spawn();
            self.ffmpeg = Some(child.map_err(|e| format!("starting ffmpeg: {e}"))?);
        }
        let pipe = self.ffmpeg.as_mut().and_then(|f| f.stdin.as_mut());
        pipe.ok_or("ffmpeg has no input")?
            .write_all(&picture)
            .map_err(|e| format!("ffmpeg stopped: {e}"))
    }

    fn hear(&mut self, samples: &[f32], file: &Path) -> std::io::Result<()> {
        if self.sound.is_none() {
            self.sound = Some(BufWriter::new(File::create(beside(file, "sound.raw"))?));
        }
        if let Some(sound) = &mut self.sound {
            for s in samples {
                let s = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
                sound.write_all(&s.to_le_bytes())?;
            }
        }
        Ok(())
    }

    /// The pictures and the sound into one file.
    fn finish(&mut self, file: &Path) -> Result<(), String> {
        let mut child = self.ffmpeg.take().ok_or("no pictures")?;
        drop(child.stdin.take());
        let done = child.wait().map_err(|e| e.to_string())?;
        if !done.success() {
            return Err("ffmpeg couldn't make the pictures".into());
        }
        if let Some(mut sound) = self.sound.take() {
            sound.flush().map_err(|e| e.to_string())?;
        }
        let (pictures, sound) = (beside(file, "pictures.mp4"), beside(file, "sound.raw"));
        let done = Command::new("ffmpeg")
            .args(["-y", "-loglevel", "error", "-i"])
            .arg(&pictures)
            .args(["-f", "s16le", "-ar", &OUTPUT_RATE.to_string(), "-ac", "2"])
            .arg("-i")
            .arg(&sound)
            .args([
                "-c:v", "copy", "-c:a", "aac", "-b:a", "256k", "-ar", "48000",
            ])
            .args(["-movflags", "+faststart"])
            .arg(file)
            .status()
            .map_err(|e| e.to_string())?;
        if !done.success() {
            return Err("ffmpeg couldn't join the pictures and the sound".into());
        }
        for part in [pictures, sound] {
            std::fs::remove_file(&part).map_err(|e| format!("{}: {e}", part.display()))?;
        }
        Ok(())
    }
}

/// The sidebar is out in a video, base or no base: it's what people know
/// the game by.
fn open_sidebar(mut sidebar: ResMut<crate::sidebar::Sidebar>) {
    sidebar.view.active = true;
    sidebar.dirty = true;
}

/// Keeps the camera on its path.
fn look(
    video: Res<Video>,
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    map_size: Res<MapSize>,
    mut camera: Single<&mut Transform, With<MapCamera>>,
) {
    let at = game.ticks as f32 + fixed.overstep_fraction();
    if let Some(cell) = along(&video.path, at) {
        let pixel = (cell + 0.5) * CELL_PIXELS as f32;
        let at = world_at(pixel, &game.world.bounds, map_size.0);
        camera.translation.x = at.x;
        camera.translation.y = at.y;
    }
}

#[allow(clippy::too_many_arguments)]
fn record(
    mut commands: Commands,
    mut video: ResMut<Video>,
    game: Res<Game>,
    ending: Res<Ending>,
    mixer: Res<SharedMixer>,
    time: Res<Time>,
    mut step: ResMut<TimeUpdateStrategy>,
    mut exit: MessageWriter<AppExit>,
) {
    let video = &mut *video;
    let output = video.output.clone();
    let Ok(mut out) = output.lock() else {
        exit.write(AppExit::error());
        return;
    };
    if let Some(e) = &out.failed {
        error!("no video: {e}");
        exit.write(AppExit::error());
        return;
    }
    let picture = Duration::from_secs(1) / RATE;
    if video.waiting {
        if out.taken == video.frames {
            video.waiting = false;
            *step = TimeUpdateStrategy::ManualDuration(picture);
        }
        return;
    }
    let over = game.ticks > video.to || (video.frames > 0 && !ending.is_playing());
    if over {
        match out.finish(&video.file) {
            Ok(()) => {
                let seconds = video.frames as f64 / f64::from(RATE);
                info!("{seconds:.1} s of video in {}", video.file.display());
                exit.write(AppExit::Success);
            }
            Err(e) => {
                error!("no video: {e}");
                exit.write(AppExit::error());
            }
        }
        return;
    }
    if game.ticks < video.from {
        // What's heard on the way there goes by unrecorded.
        let frames = (time.delta_secs_f64() * f64::from(OUTPUT_RATE)) as usize;
        if let Ok(mut mixer) = mixer.0.lock() {
            mixer.render(&mut vec![0.0; frames * 2]);
        }
        let left = video.from - game.ticks;
        *step = TimeUpdateStrategy::ManualDuration(if left > STEADY {
            HURRY
        } else if left > 2 {
            Duration::from_secs_f64(crate::live::tick_seconds(game.speed))
        } else {
            picture
        });
        return;
    }
    video.frames += 1;
    // The sound up to the end of this picture, counted from the start, so
    // that the two never drift apart.
    let until = video.frames * u64::from(OUTPUT_RATE) / u64::from(RATE);
    let mut samples = vec![0.0; (until - video.sound_frames) as usize * 2];
    video.sound_frames = until;
    if let Ok(mut mixer) = mixer.0.lock() {
        mixer.render(&mut samples);
    }
    if let Err(e) = out.hear(&samples, &video.file) {
        out.failed = Some(format!("writing the sound: {e}"));
    }
    drop(out);
    let file = video.file.clone();
    commands.spawn(Screenshot::primary_window()).observe(
        move |captured: On<ScreenshotCaptured>| {
            if let Ok(mut out) = output.lock() {
                if let Err(e) = out.picture(&captured.image, &file) {
                    out.failed = Some(e);
                }
                out.taken += 1;
            }
        },
    );
    video.waiting = true;
    *step = TimeUpdateStrategy::ManualDuration(Duration::ZERO);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_camera_goes_from_stop_to_stop() {
        let path = parse_path("100:10,20 200:30,20").unwrap();
        assert_eq!(along(&path, 50.0), Some(Vec2::new(10.0, 20.0)));
        assert_eq!(along(&path, 150.0), Some(Vec2::new(20.0, 20.0)));
        assert_eq!(along(&path, 900.0), Some(Vec2::new(30.0, 20.0)));
        assert_eq!(along(&[], 5.0), None);
        assert!(parse_path("100:10").is_err());
        assert!(parse_path("100:1,1 100:2,2").is_err());
    }
}
