//! Starting without a terminal: a downloaded copy is double-clicked, so what
//! would be printed is shown in a box, and if the player's copy of the game
//! isn't found, they're asked for its folder, which is kept for next time.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};

use crate::score::user_file;

/// Holds the folder the player picked, in their data folder.
const KEPT: &str = "DATAFOLDER.TXT";

/// What went wrong last time, for a bug report.
const CRASH: &str = "CRASH.TXT";

const NEEDS: &str = "rustydawn plays with the files of your own copy of the Command & Conquer \
     Remastered Collection, and couldn't find one in Steam's folders.";

/// Where a Mac's player gets those files: the Mac's Steam won't install them.
const ON_A_MAC: &str = "\n\nSteam on a Mac doesn't install the game, but its files can be \
     downloaded: see README.txt, which came with rustydawn.";

/// Nobody is reading a terminal. The Windows release has none; elsewhere, a
/// double-click gives no arguments.
pub fn is_clicked() -> bool {
    cfg!(all(windows, not(debug_assertions))) || std::env::args_os().len() == 1
}

/// Shows an error in a box.
pub fn show_error(text: &str) {
    MessageDialog::new()
        .set_level(MessageLevel::Error)
        .set_title("rustydawn")
        .set_description(text)
        .set_buttons(MessageButtons::Ok)
        .show();
}

/// The game's data folder: as [`td_assets::locate_data`] finds it, or the
/// one picked before, or (if `ask`) the one the player picks now.
pub fn data_folder(explicit: Option<&Path>, ask: bool) -> Result<PathBuf> {
    let missing = match td_assets::locate_data(explicit) {
        Ok(dir) => return Ok(dir),
        Err(e) => e,
    };
    if let Some(dir) = kept() {
        return Ok(dir);
    }
    if !ask {
        return Err(missing);
    }
    let mac = if cfg!(target_os = "macos") {
        ON_A_MAC
    } else {
        ""
    };
    let mut text = format!(
        "{NEEDS}{mac}\n\nIf you have it somewhere else, press OK and pick its folder \
         (CnCRemastered, or whatever yours is called)."
    );
    loop {
        let answer = MessageDialog::new()
            .set_level(MessageLevel::Info)
            .set_title("rustydawn: where is the game?")
            .set_description(&text)
            .set_buttons(MessageButtons::OkCancel)
            .show();
        if answer != MessageDialogResult::Ok {
            return Err(missing);
        }
        let picked = FileDialog::new()
            .set_title("The Remastered Collection's folder")
            .pick_folder()
            .context("no folder was picked")?;
        if let Some(dir) = td_assets::locate::data_within(&picked) {
            keep(&dir);
            return Ok(dir);
        }
        text = format!(
            "Tiberian Dawn's files aren't in {}.\n\nPress OK to pick another folder. The right \
             one has a folder called Data in it.",
            picked.display()
        );
    }
}

/// The folder picked before, if the game is still there.
fn kept() -> Option<PathBuf> {
    let text = std::fs::read_to_string(user_file(KEPT)?).ok()?;
    td_assets::locate::data_within(Path::new(text.trim()))
}

fn keep(dir: &Path) {
    write(KEPT, &dir.display().to_string());
}

fn write(name: &str, text: &str) {
    let Some(path) = user_file(name) else {
        return;
    };
    let written = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| std::fs::write(&path, text));
    if let Err(e) = written {
        eprintln!("couldn't write {}: {e}", path.display());
    }
}

/// Keeps what a crash says in a file as well: without a terminal it would be
/// lost.
pub fn keep_crashes() {
    let print = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        write(
            CRASH,
            &format!(
                "rustydawn {} ({})\n{info}\n",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS
            ),
        );
        print(info);
    }));
}
