//! Recording frames for the dev log: a screenshot of the window after each
//! tick in a range (`--frames DIR --frames-from TICK --frames-to TICK`),
//! saved as `DIR/TICK.png`, then the game quits. With a command log the
//! game is the same each time, so runs can be recorded again, or side by
//! side with other settings, tick for tick.
//!
//! The game waits while each screenshot is saved, so each frame is its
//! tick's however fast the game runs. `--frames-look X,Y` keeps the camera
//! on a cell through the recording; `--frames-switch TICK` changes the lighting there, as `L` does.

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use td_assets::scenario_map::CELL_PIXELS;

use crate::lighting::{Lighting, LightingSettings};
use crate::live::Game;
use crate::map_camera::{MapCamera, MapSize};
use crate::render::world_at;

#[derive(Resource)]
pub struct Frames {
    pub dir: PathBuf,
    pub from: u32,
    pub to: u32,
    pub look: Option<(i32, i32)>,
    pub switch: Option<u32>,
}

pub struct FramesPlugin(pub Frames);

impl Plugin for FramesPlugin {
    fn build(&self, app: &mut App) {
        let frames = Frames {
            dir: self.0.dir.clone(),
            ..self.0
        };
        app.insert_resource(frames).add_systems(
            Update,
            // Before the camera is kept over the map, or the two would
            // take turns placing it, and the view would shake.
            record
                .after(crate::live::LiveSet)
                .before(crate::map_camera::clamp),
        );
    }
}

#[derive(Default)]
struct Progress {
    switched: bool,
    /// The screenshot being saved: the game waits for it, so that each
    /// frame is its tick's, however fast the game runs.
    waiting: Option<PathBuf>,
    last: Option<u32>,
    done_at: Option<f32>,
}

#[allow(clippy::too_many_arguments)]
fn record(
    mut commands: Commands,
    frames: Res<Frames>,
    mut game: ResMut<Game>,
    map_size: Res<MapSize>,
    time: Res<Time<Real>>,
    mut lighting: ResMut<LightingSettings>,
    mut camera: Single<&mut Transform, With<MapCamera>>,
    mut progress: Local<Progress>,
    mut exit: MessageWriter<AppExit>,
) {
    if let Some(path) = &progress.waiting {
        if !path.exists() {
            return;
        }
        progress.waiting = None;
        game.paused = false;
    }
    let tick = game.ticks;
    // The camera stays on its spot from the start, so whoever watches the
    // window sees what the pictures will show.
    if let Some((x, y)) = frames.look
        && tick <= frames.to
    {
        let cell = CELL_PIXELS as f32;
        let pixel = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * cell;
        let at = world_at(pixel, &game.world.bounds, map_size.0);
        camera.translation.x = at.x;
        camera.translation.y = at.y;
    }
    if let Some(switch) = frames.switch
        && !progress.switched
        && tick >= switch
    {
        progress.switched = true;
        lighting.mode = match lighting.mode {
            Lighting::Off => Lighting::Night,
            Lighting::Night => Lighting::NightVision,
            Lighting::NightVision => Lighting::Off,
        };
    }
    if (frames.from..=frames.to).contains(&tick) && progress.last != Some(tick) {
        progress.last = Some(tick);
        let path = frames.dir.join(format!("{tick:05}.png"));
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(path.clone()));
        game.paused = true;
        progress.waiting = Some(path);
    }
    if tick > frames.to {
        let now = time.elapsed_secs();
        let since = *progress.done_at.get_or_insert(now);
        let last = frames.dir.join(format!("{:05}.png", frames.to));
        if last.exists() || now - since > 20.0 {
            info!("frames saved in {}", frames.dir.display());
            exit.write(AppExit::Success);
        }
    }
}
