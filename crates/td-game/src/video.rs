//! Recording a video (`--video FILE.mp4`), from `--frames-from` to
//! `--frames-to`: 60 pictures a second at the game's speed, gliding between
//! ticks as in play, with the sound as it's heard from the view, and no
//! music. ffmpeg, which has to be installed, puts it together.
//!
//! The game's clock is driven from here: it moves on a sixtieth of a second
//! for each picture and stands still until that picture is taken, so a slow
//! computer makes the same video. `--video-path` moves the camera, zooms it,
//! and cuts from shot to shot.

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

/// Where the camera is at a tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    tick: u32,
    /// The cell in the middle of the view, which may be part way over.
    at: Vec2,
    /// Screen pixels per map pixel.
    zoom: f32,
}

/// A stretch of the game to record, and the camera's way through it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    from: u32,
    /// The tick after its last.
    to: u32,
    stops: Vec<Stop>,
}

/// `TICK:X,Y` or `TICK:X,Y,ZOOM` stops with spaces between them, and a `|`
/// between shots. A stop without a zoom keeps the one before (`zoom`, to
/// begin with).
///
/// One shot, or none, is recorded over `whole`, the ticks asked for. Of
/// several, each is recorded from its first stop to its last, and what
/// happens between them isn't.
pub fn parse_shots(text: &str, zoom: f32, whole: (u32, u32)) -> Result<Vec<Shot>, String> {
    let mut shots: Vec<Shot> = Vec::new();
    let mut zoom = zoom;
    for shot in text.split('|') {
        let mut stops: Vec<Stop> = Vec::new();
        for stop in shot.split_whitespace() {
            let wrong = || format!("{stop}: expected TICK:X,Y or TICK:X,Y,ZOOM");
            let (tick, at) = stop.split_once(':').ok_or_else(wrong)?;
            let tick = tick.parse().map_err(|_| wrong())?;
            let numbers: Result<Vec<f32>, _> = at.split(',').map(str::parse).collect();
            let at = match numbers.map_err(|_| wrong())?[..] {
                [x, y] => Vec2::new(x, y),
                [x, y, z] if (0.5..=8.0).contains(&z) => {
                    zoom = z;
                    Vec2::new(x, y)
                }
                _ => return Err(wrong()),
            };
            let early = match (stops.last(), shots.last()) {
                (Some(last), _) => tick <= last.tick,
                (None, Some(shot)) => tick < shot.to,
                (None, None) => false,
            };
            if early {
                return Err(format!("{stop}: the ticks have to go up"));
            }
            stops.push(Stop { tick, at, zoom });
        }
        let (from, to) = match (stops.first(), stops.last()) {
            _ if !text.contains('|') => (whole.0, whole.1 + 1),
            (Some(first), Some(last)) if first.tick < last.tick => (first.tick, last.tick),
            _ => return Err("a shot needs a stop to start at and one to end at".into()),
        };
        shots.push(Shot { from, to, stops });
    }
    Ok(shots)
}

/// The camera's cell and zoom at a time in ticks, easing from stop to stop.
fn along(stops: &[Stop], at: f32) -> Option<(Vec2, f32)> {
    let next = stops.iter().position(|s| s.tick as f32 > at);
    match next {
        Some(0) => stops.first().map(|s| (s.at, s.zoom)),
        None => stops.last().map(|s| (s.at, s.zoom)),
        Some(i) => {
            let (a, b) = (stops[i - 1], stops[i]);
            let t = (at - a.tick as f32) / (b.tick - a.tick) as f32;
            let t = t * t * (3.0 - 2.0 * t);
            Some((a.at.lerp(b.at, t), a.zoom * (b.zoom / a.zoom).powf(t)))
        }
    }
}

/// The shot being recorded at a tick, or the next one.
fn shot_at(shots: &[Shot], tick: u32) -> Option<usize> {
    shots.iter().position(|s| tick < s.to)
}

pub struct VideoPlugin {
    pub file: PathBuf,
    pub shots: Vec<Shot>,
}

impl Plugin for VideoPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Video {
            file: self.file.clone(),
            shots: self.shots.clone(),
            shot: None,
            held: Vec::new(),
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
                .after(crate::map_camera::edge_scroll)
                .before(crate::map_camera::clamp),
        )
        // After the tick's sounds have gone to the mixer.
        .add_systems(Last, record);
    }
}

#[derive(Resource)]
struct Video {
    file: PathBuf,
    shots: Vec<Shot>,
    /// The shot the last picture was of.
    shot: Option<usize>,
    /// The last picture's sound, not yet written: it fades out if there's a
    /// cut after it.
    held: Vec<f32>,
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

/// Fades a picture's worth of sound in or out, so a cut doesn't click.
fn fade(samples: &mut [f32], out: bool) {
    let frames = (samples.len() / 2).max(1) as f32;
    for (i, pair) in samples.chunks_mut(2).enumerate() {
        let t = (i as f32 + 0.5) / frames;
        for s in pair {
            *s *= if out { 1.0 - t } else { t };
        }
    }
}

/// Keeps the camera on its path.
fn look(
    video: Res<Video>,
    game: Res<Game>,
    fixed: Res<Time<Fixed>>,
    map_size: Res<MapSize>,
    camera: Single<(&mut Transform, &mut Projection), With<MapCamera>>,
) {
    let at = game.ticks as f32 + fixed.overstep_fraction();
    let Some(shot) = shot_at(&video.shots, game.ticks) else {
        return;
    };
    if let Some((cell, zoom)) = along(&video.shots[shot].stops, at) {
        let (mut camera, mut projection) = camera.into_inner();
        crate::map_camera::set_scale(&mut projection, 1.0 / zoom);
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
    let shot =
        shot_at(&video.shots, game.ticks).filter(|_| video.frames == 0 || ending.is_playing());
    let Some(shot) = shot else {
        let held = std::mem::take(&mut video.held);
        if let Err(e) = out.hear(&held, &video.file) {
            error!("writing the sound: {e}");
        }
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
    };
    let from = video.shots[shot].from;
    if game.ticks < from {
        // What's heard on the way there goes by unrecorded.
        let frames = (time.delta_secs_f64() * f64::from(OUTPUT_RATE)) as usize;
        if let Ok(mut mixer) = mixer.0.lock() {
            mixer.render(&mut vec![0.0; frames * 2]);
        }
        let left = from - game.ticks;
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
    let cut = video
        .shot
        .is_some_and(|last| last != shot && video.shots[last].to < from);
    if cut {
        fade(&mut video.held, true);
        fade(&mut samples, false);
    }
    video.shot = Some(shot);
    let heard = std::mem::replace(&mut video.held, samples);
    if let Err(e) = out.hear(&heard, &video.file) {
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

    const WHOLE: (u32, u32) = (0, 900);

    #[test]
    fn the_camera_goes_from_stop_to_stop() {
        let shots = parse_shots("100:10,20 200:30,20", 2.0, WHOLE).unwrap();
        assert_eq!((shots[0].from, shots[0].to), (0, 901));
        let at = |t| along(&shots[0].stops, t);
        assert_eq!(at(50.0), Some((Vec2::new(10.0, 20.0), 2.0)));
        assert_eq!(at(150.0), Some((Vec2::new(20.0, 20.0), 2.0)));
        assert_eq!(at(900.0), Some((Vec2::new(30.0, 20.0), 2.0)));
        let none = parse_shots("", 2.0, WHOLE).unwrap();
        assert_eq!(along(&none[0].stops, 5.0), None);
        for wrong in ["100:10", "100:1,1 100:2,2", "100:1,1,90", "1:1,1,2,3"] {
            assert!(parse_shots(wrong, 2.0, WHOLE).is_err(), "{wrong}");
        }
    }

    #[test]
    fn it_zooms_and_cuts() {
        let shots = parse_shots(
            "100:1,1,2 200:1,1,4 | 200:5,5 300:6,6 | 400:7,7,3 500:7,7",
            2.0,
            WHOLE,
        );
        let shots = shots.unwrap();
        // Halfway from 2x to 4x, as the eye has it.
        let (_, zoom) = along(&shots[0].stops, 150.0).unwrap();
        assert!((zoom - 8.0_f32.sqrt()).abs() < 0.001);
        assert_eq!(shots[1].stops[0].zoom, 4.0, "kept from the shot before");
        let now = |t| shot_at(&shots, t);
        assert_eq!(
            [0, 199, 200, 350, 499, 500].map(now),
            [Some(0), Some(0), Some(1), Some(2), Some(2), None]
        );
        assert!(parse_shots("100:1,1 200:1,1 | 150:1,1 300:1,1", 2.0, WHOLE).is_err());
        assert!(parse_shots("100:1,1 200:1,1 | 300:1,1", 2.0, WHOLE).is_err());
    }
}
