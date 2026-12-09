//! The Bevy front end. For now it is a map viewer: it loads a scenario through
//! `td-assets`, draws its ground layer with the reference renderer, and shows the
//! playable area in a resizable window you can pan and zoom.
//!
//! This viewer isn't the game screen. The original's tactical view (fixed size, 1:1
//! pixels, with the sidebar) comes with the UI phase; resizing and zooming will then
//! be opt-in presentation features, per docs/PLAN.md.

use std::path::PathBuf;

use anyhow::Result;
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use clap::Parser;
use td_assets::GameData;
use td_assets::scenario_map::{load_map, playable_rgba, render_map};

mod map_camera;

#[derive(Parser)]
#[command(
    about = "rustydawn: shows a scenario's map (pan with the arrow keys, WASD or a right-button drag; zoom with the mouse wheel or +/-)"
)]
struct Cli {
    /// Scenario to show, e.g. SCG01EA (GDI mission 1) or SCB05EA.
    #[arg(default_value = "SCG01EA")]
    scenario: String,
    /// The game's classic data folder: `.../CnCRemastered/Data/CNCDATA/TIBERIAN_DAWN`.
    #[arg(long, env = "RUSTYDAWN_TD_DATA")]
    data: PathBuf,
    /// The C runtime rand()'s starting state, which picks Tiberium art. The real
    /// single-player game starts it at 1.
    #[arg(long, default_value_t = 1)]
    seed: u32,
    /// Save a screenshot here once the map is on screen, then quit.
    #[arg(long)]
    screenshot: Option<PathBuf>,
}

/// The map picture, built before the app starts.
#[derive(Resource)]
struct MapPicture {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

#[derive(Resource)]
struct ScreenshotTo(PathBuf);

fn load(cli: &Cli) -> Result<MapPicture> {
    let mut data = anyhow::Context::with_context(GameData::open(&cli.data), || {
        format!("opening game data in {}", cli.data.display())
    })?;
    let scenario = cli.scenario.to_ascii_uppercase();
    let (map, art) = load_map(&mut data, &scenario, cli.seed)?;
    let page = render_map(&map, &art);
    let (width, height, rgba) = playable_rgba(&page, &map.bounds, &art.palette);
    Ok(MapPicture {
        width,
        height,
        rgba,
    })
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    // Load before opening a window, so a bad path or scenario is a plain error.
    let picture = load(&cli)?;
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: format!("rustydawn: {}", cli.scenario.to_ascii_uppercase()),
                    ..default()
                }),
                ..default()
            })
            // Pixel art: no smoothing when zoomed.
            .set(ImagePlugin::default_nearest()),
    )
    .add_plugins(map_camera::MapCameraPlugin {
        map_size: Vec2::new(picture.width as f32, picture.height as f32),
    })
    .insert_resource(ClearColor(Color::BLACK))
    .insert_resource(picture)
    .add_systems(Startup, spawn_map);
    if let Some(path) = cli.screenshot {
        // The screenshot counts as saved once the file exists, so an old one would
        // end the run before the new one is written.
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                return Err(
                    anyhow::Error::new(e).context(format!("removing the old {}", path.display()))
                );
            }
        }
        app.insert_resource(ScreenshotTo(path))
            .add_systems(Update, take_screenshot);
    }
    app.run();
    Ok(())
}

fn spawn_map(mut commands: Commands, picture: Res<MapPicture>, mut images: ResMut<Assets<Image>>) {
    let image = Image::new(
        Extent3d {
            width: picture.width,
            height: picture.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        picture.rgba.clone(),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    // The sprite is centred on the origin; the camera module keeps the view on it.
    commands.spawn(Sprite::from_image(images.add(image)));
    commands.remove_resource::<MapPicture>();
}

/// Waits for the window to be on screen (frame counts alone aren't enough: the
/// compositor can take a moment to show a new window), saves a screenshot, then
/// quits once the file exists, or after 20 seconds if it never appears.
fn take_screenshot(
    mut commands: Commands,
    target: Res<ScreenshotTo>,
    time: Res<Time>,
    mut requested: Local<bool>,
    mut exit: MessageWriter<AppExit>,
) {
    let elapsed = time.elapsed_secs();
    if !*requested && elapsed > 1.5 {
        *requested = true;
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(target.0.clone()));
    }
    if *requested && target.0.exists() {
        info!("screenshot saved to {}", target.0.display());
        exit.write(AppExit::Success);
    } else if elapsed > 20.0 {
        error!("no screenshot after {elapsed:.0} s");
        exit.write(AppExit::error());
    }
}
