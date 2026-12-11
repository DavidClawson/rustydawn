//! The window as the player left it, kept in `window.ini` in the user's
//! data folder: its size, whether it was fullscreen, and the map's zoom.
//! The first time, with nothing kept, the window opens maximized, since a
//! bigger window shows more of the battlefield.
//!
//! Not when recording (`--screenshot`, `--frames`): those open at the
//! window's default size and leave the file alone, so that what they
//! record doesn't depend on how the game was last played.

use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowMode};

use crate::map_camera::Zoom;
use crate::score::user_file;

/// What's kept.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct WindowState {
    /// The window's size in logical pixels, when not fullscreen.
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    /// Screen pixels per map pixel.
    pub zoom: f32,
}

fn path() -> Option<std::path::PathBuf> {
    user_file("window.ini")
}

impl WindowState {
    /// As last kept, if it was.
    pub fn load() -> Option<Self> {
        let text = std::fs::read_to_string(path()?).ok()?;
        read(&text)
    }
}

/// `width=`, `height=`, `fullscreen=on/off` and `zoom=` lines; none if the
/// size is missing or silly.
fn read(text: &str) -> Option<WindowState> {
    let (mut width, mut height, mut fullscreen, mut zoom) = (None, None, false, 2.0);
    for line in text.lines() {
        match line.trim().split_once('=') {
            Some(("width", v)) => width = v.trim().parse().ok(),
            Some(("height", v)) => height = v.trim().parse().ok(),
            Some(("fullscreen", v)) => fullscreen = v.trim() == "on",
            Some(("zoom", v)) => zoom = v.trim().parse().unwrap_or(zoom),
            _ => {}
        }
    }
    let (width, height): (u32, u32) = (width?, height?);
    ((320..=16384).contains(&width) && (200..=16384).contains(&height)).then_some(WindowState {
        width,
        height,
        fullscreen,
        zoom,
    })
}

fn write(state: &WindowState) -> String {
    format!(
        "# rustydawn's window, as last left.\n\
         width={}\nheight={}\nfullscreen={}\nzoom={}\n",
        state.width,
        state.height,
        if state.fullscreen { "on" } else { "off" },
        state.zoom
    )
}

/// Keeps the window's state, once it has stayed the same for a moment.
pub struct WindowStatePlugin {
    /// The state as the game started, if it was kept; with none, the
    /// window is maximized.
    pub kept: Option<WindowState>,
}

impl Plugin for WindowStatePlugin {
    fn build(&self, app: &mut App) {
        if self.kept.is_none() {
            app.add_systems(Startup, maximize);
        }
        app.insert_resource(Kept(self.kept))
            .add_systems(Update, keep);
    }
}

/// As last written.
#[derive(Resource)]
struct Kept(Option<WindowState>);

fn maximize(mut window: Single<&mut Window, With<PrimaryWindow>>) {
    window.set_maximized(true);
}

/// Seconds a change has to last before it's written.
const SETTLE: f32 = 1.0;

fn keep(
    time: Res<Time>,
    zoom: Res<Zoom>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut kept: ResMut<Kept>,
    mut pending: Local<Option<(WindowState, f32)>>,
) {
    let fullscreen = window.mode != WindowMode::Windowed;
    let last = kept.0;
    let (width, height) = match (fullscreen, last) {
        // A fullscreen window's size is the screen's: keep the windowed one.
        (true, Some(last)) => (last.width, last.height),
        _ => (
            window.width().round() as u32,
            window.height().round() as u32,
        ),
    };
    let now = WindowState {
        width,
        height,
        fullscreen,
        zoom: zoom.factor(),
    };
    if Some(now) == last || read(&write(&now)).is_none() {
        *pending = None;
        return;
    }
    let since = match *pending {
        Some((state, since)) if state == now => since,
        _ => time.elapsed_secs(),
    };
    *pending = Some((now, since));
    if time.elapsed_secs() - since < SETTLE {
        return;
    }
    *pending = None;
    kept.0 = Some(now);
    let Some(path) = path() else {
        return;
    };
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, write(&now)));
    if let Err(e) = written {
        warn!("saving the window to {}: {e}", path.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_file_reads_back() {
        let state = WindowState {
            width: 2560,
            height: 1369,
            fullscreen: true,
            zoom: 0.75,
        };
        assert_eq!(read(&write(&state)), Some(state));
        assert_eq!(read("width=10\nheight=10\n"), None, "too small");
        assert_eq!(read("zoom=3\n"), None, "no size");
    }
}
