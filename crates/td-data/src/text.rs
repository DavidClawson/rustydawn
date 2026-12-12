//! The numbers of the game's strings in `CONQUER.ENG` (and the other
//! languages' tables), as the code names them.
//!
//! port: CONQUER.H (the TXT_ defines)

pub const TXT_YES: usize = 18;
/// "Start New Game"
pub const TXT_START_NEW_GAME: usize = 25;
/// "Intro & Sneak Peek"
pub const TXT_INTRO: usize = 26;
/// "Load Mission"
pub const TXT_LOAD_MISSION: usize = 53;
/// "Exit Game"
pub const TXT_EXIT_GAME: usize = 64;
/// "Multiplayer Game"
pub const TXT_MULTIPLAYER_GAME: usize = 210;
/// "GLOBAL DEFENSE INITIATIVE"
pub const TXT_GDI_NAME: usize = 660;
/// "BROTHERHOOD OF NOD"
pub const TXT_NOD_NAME: usize = 661;
/// "SELECT TRANSMISSION"
pub const TXT_SEL_TRANS: usize = 662;
/// "Select a target"
pub const TXT_SEL_TARGET: usize = 675;
/// "New Missions"
pub const TXT_NEW_MISSIONS: usize = 711;
/// "Internet Game"
pub const TXT_INTERNET: usize = 732;
pub const TXT_NO: usize = 19;
/// "OK"
pub const TXT_OK: usize = 37;
/// "Accomplished"
pub const TXT_SCENARIO_WON: usize = 22;
/// "Failed"
pub const TXT_SCENARIO_LOST: usize = 23;
/// "Sidebar"
pub const TXT_TAB_SIDEBAR: usize = 178;
/// "Options"
pub const TXT_TAB_BUTTON_CONTROLS: usize = 179;
/// "Mission Objective"
pub const TXT_OBJECTIVE: usize = 646;
/// "Mission"
pub const TXT_MISSION: usize = 647;
/// "Would you like to replay this mission?"
pub const TXT_TO_REPLAY: usize = 656;
/// "2,728,000", the first of the countries' populations (TXT_MAP_P01 to P36).
pub const TXT_MAP_P01: usize = 338;
/// "24,900 SQ. MI.", the first of their areas (TXT_MAP_A00 to A16).
pub const TXT_MAP_A00: usize = 374;
/// "RIGA", the first of their capitals (TXT_MAP_C00 to C35).
pub const TXT_MAP_C00: usize = 391;
/// "NEGLIGIBLE", the first of their economies (TXT_MAP_GDP00 to GDP29).
pub const TXT_MAP_GDP00: usize = 427;
/// "JELGAVA", the first of their points of conflict (TXT_MAP_PC00 to PC42).
pub const TXT_MAP_PC00: usize = 457;
/// "GDI PROGRESSION"
pub const TXT_MAP_GDI: usize = 500;
/// "NOD PROGRESSION"
pub const TXT_MAP_NOD: usize = 501;
/// "LOCATING COORDINATES"
pub const TXT_MAP_LOCATE: usize = 502;
/// "OF NEXT MISSION"
pub const TXT_MAP_NEXT_MISSION: usize = 503;
/// "SELECT TERRITORY"
pub const TXT_MAP_SELECT: usize = 504;
/// "TO ATTACK"
pub const TXT_MAP_TO_ATTACK: usize = 505;
/// "POPULATION:", the first of GDI's headings (TXT_MAP_GDISTAT0 to 6).
pub const TXT_MAP_GDISTAT0: usize = 506;
/// "EXPENDABILITY:", the first of Nod's own headings (TXT_MAP_NODSTAT0 to 4).
pub const TXT_MAP_NODSTAT0: usize = 513;
/// "LATVIA", the first of the countries' names (TXT_MAP_COUNTRYNAME0 to 34).
pub const TXT_MAP_COUNTRYNAME0: usize = 518;
/// "REPUBLIC", the first of the governments (TXT_MAP_GOVT0 to 11).
pub const TXT_MAP_GOVT0: usize = 553;
/// "LOCAL MILITIA", the first of GDI's armies (TXT_MAP_ARMY0 to 5).
pub const TXT_MAP_ARMY0: usize = 565;
/// "RESPECTABLE", the first of Nod's military strengths (TXT_MAP_MILITARY0 to 4).
pub const TXT_MAP_MILITARY0: usize = 571;
/// "CLICK TO CONTINUE"
pub const TXT_MAP_CLICK2: usize = 576;
/// "TIME:"
pub const TXT_SCORE_TIME: usize = 580;
/// "LEADERSHIP:"
pub const TXT_SCORE_LEAD: usize = 581;
/// "EFFICIENCY:"
pub const TXT_SCORE_EFFI: usize = 582;
/// "TOTAL SCORE:"
pub const TXT_SCORE_TOTA: usize = 583;
/// "CASUALTIES:"
pub const TXT_SCORE_CASU: usize = 584;
/// "NEUTRAL:"
pub const TXT_SCORE_NEUT: usize = 585;
/// "GDI:"
pub const TXT_SCORE_GDI: usize = 586;
/// "BUILDINGS LOST"
pub const TXT_SCORE_BUIL: usize = 587;
/// "BUILDINGS"
pub const TXT_SCORE_BUIL1: usize = 588;
/// "LOST:"
pub const TXT_SCORE_BUIL2: usize = 589;
/// "TOP SCORES"
pub const TXT_SCORE_TOP: usize = 590;
/// "ENDING CREDITS:"
pub const TXT_SCORE_ENDCRED: usize = 591;
/// "%dh %dm"
pub const TXT_SCORE_TIMEFORMAT1: usize = 592;
/// "%dm"
pub const TXT_SCORE_TIMEFORMAT2: usize = 593;
/// "NOD:"
pub const TXT_SCORE_NOD: usize = 594;
/// "READING IMAGE DATA"; this and the next six came with the Windows 95
/// version, and aren't in the Remaster's tables.
pub const TXT_READING_IMAGE_DATA: usize = 742;
/// "ANALYZING"
pub const TXT_ANALYZING: usize = 743;
/// "ENHANCING IMAGE DATA"
pub const TXT_ENHANCING_IMAGE_DATA: usize = 744;
/// "ISOLATING OPERATIONAL"
pub const TXT_ISOLATING_OPERATIONAL_THEATER: usize = 745;
/// "ESTABLISHING TRADITIONAL"
pub const TXT_ESTABLISHING_TRADITIONAL_BOUNDARIES: usize = 746;
/// "FOR VISUAL REFERENCE"
pub const TXT_FOR_VISUAL_REFERENCE: usize = 747;
/// "ENHANCING IMAGE"
pub const TXT_ENHANCING_IMAGE: usize = 748;
/// "Cancel"
pub const TXT_CANCEL: usize = 27;
/// "Save Mission"
pub const TXT_SAVE_MISSION: usize = 54;
/// "Delete Mission"
pub const TXT_DELETE_MISSION: usize = 55;
/// "Load"
pub const TXT_LOAD_BUTTON: usize = 56;
/// "Save"
pub const TXT_SAVE_BUTTON: usize = 57;
/// "Delete"
pub const TXT_DELETE_BUTTON: usize = 58;
/// "Game Controls"
pub const TXT_GAME_CONTROLS: usize = 59;
/// "Resume Mission"
pub const TXT_RESUME_MISSION: usize = 61;
/// "Abort Mission"
pub const TXT_QUIT_MISSION: usize = 63;
/// "Options"
pub const TXT_OPTIONS: usize = 65;
/// "Do you want to abort the mission?"
pub const TXT_CONFIRM_EXIT: usize = 216;
/// "Mission Description"
pub const TXT_MISSION_DESCRIPTION: usize = 217;
/// "Error loading game!"
pub const TXT_ERROR_LOADING_GAME: usize = 244;
/// "Obsolete saved game."
pub const TXT_OBSOLETE_SAVEGAME: usize = 245;
/// "You must enter a description!"
pub const TXT_MUSTENTER_DESCRIPTION: usize = 246;
/// "Error saving game!"
pub const TXT_ERROR_SAVING_GAME: usize = 247;
/// "Delete this file?"
pub const TXT_DELETE_FILE_QUERY: usize = 248;
/// "[EMPTY SLOT]"
pub const TXT_EMPTY_SLOT: usize = 249;
/// "Restate"
pub const TXT_RESTATE_MISSION: usize = 636;
/// "No saved games available."
pub const TXT_NO_SAVES: usize = 648;
/// "(old)"
pub const TXT_OLD_GAME: usize = 692;
/// "Game Saved"
pub const TXT_GAME_WAS_SAVED: usize = 699;
/// "Abort"
pub const TXT_ABORT: usize = 704;
/// "Restart"
pub const TXT_RESTART: usize = 705;
/// "Mission is loading.\rPlease wait..."
pub const TXT_LOADING: usize = 707;
/// "Video"
pub const TXT_VIDEO: usize = 642;
/// "Mission is restarting.\rPlease wait..."
pub const TXT_RESTARTING: usize = 706;
/// "Sound Controls"
pub const TXT_SOUND_CONTROLS: usize = 60;
/// "Visual Controls"
pub const TXT_VISUAL_CONTROLS: usize = 62;
/// "BRIGHTNESS:"
pub const TXT_BRIGHTNESS: usize = 72;
/// "TINT:"
pub const TXT_TINT: usize = 75;
/// "CONTRAST:"
pub const TXT_CONTRAST: usize = 76;
/// "GAME SPEED:"
pub const TXT_SPEED: usize = 77;
/// "SCROLL RATE:"
pub const TXT_SCROLLRATE: usize = 78;
/// "COLOR:"
pub const TXT_COLOR: usize = 79;
/// "Options Menu"
pub const TXT_OPTIONS_MENU: usize = 182;
/// "SHUFFLE"
pub const TXT_SHUFFLE: usize = 185;
/// "REPEAT"
pub const TXT_REPEAT: usize = 186;
/// "Music volume:"
pub const TXT_MUSIC_VOLUME: usize = 187;
/// "Sound volume:"
pub const TXT_SOUND_VOLUME: usize = 188;
/// "On"
pub const TXT_ON: usize = 189;
/// "Off"
pub const TXT_OFF: usize = 190;
/// "Reset Values"
pub const TXT_RESET_MENU: usize = 214;
/// "Faster"
pub const TXT_FASTER: usize = 229;
/// "Slower"
pub const TXT_SLOWER: usize = 230;

/// The numbers of the types' displayed names (`full_name`).
///
/// port: CONQUER.H
const TYPE_NAMES: [(&str, usize); 112] = [
    ("TXT_E1", 101),
    ("TXT_E2", 102),
    ("TXT_E3", 103),
    ("TXT_E4", 104),
    ("TXT_E5", 105),
    ("TXT_E7", 599),
    ("TXT_RAMBO", 106),
    ("TXT_C1", 218),
    ("TXT_C2", 219),
    ("TXT_C3", 220),
    ("TXT_C4", 221),
    ("TXT_C5", 222),
    ("TXT_C6", 223),
    ("TXT_C7", 224),
    ("TXT_C8", 225),
    ("TXT_C9", 226),
    ("TXT_C10", 643),
    ("TXT_MOEBIUS", 227),
    ("TXT_DELPHI", 655),
    ("TXT_CHAN", 672),
    ("TXT_HTANK", 88),
    ("TXT_MTANK", 87),
    ("TXT_LTANK", 86),
    ("TXT_STANK", 85),
    ("TXT_FTANK", 84),
    ("TXT_VISCEROID", 651),
    ("TXT_APC", 110),
    ("TXT_MLRS", 92),
    ("TXT_JEEP", 94),
    ("TXT_DUNE_BUGGY", 89),
    ("TXT_HARVESTER", 98),
    ("TXT_ARTY", 99),
    ("TXT_MSAM", 100),
    ("TXT_HOVER", 107),
    ("TXT_MHQ", 93),
    ("TXT_GUNBOAT", 156),
    ("TXT_MCV", 157),
    ("TXT_BIKE", 158),
    ("TXT_TRIC", 235),
    ("TXT_TREX", 234),
    ("TXT_RAPT", 236),
    ("TXT_STEG", 237),
    ("TXT_TRANS", 95),
    ("TXT_A10", 96),
    ("TXT_HELI", 108),
    ("TXT_C17", 97),
    ("TXT_ORCA", 109),
    ("TXT_WEAPON_FACTORY", 171),
    ("TXT_GUARD_TOWER", 111),
    ("TXT_AGUARD_TOWER", 172),
    ("TXT_OBELISK", 173),
    ("TXT_COMMAND", 112),
    ("TXT_TURRET", 155),
    ("TXT_CONST_YARD", 116),
    ("TXT_REFINERY", 117),
    ("TXT_STORAGE", 115),
    ("TXT_HELIPAD", 113),
    ("TXT_SAM", 90),
    ("TXT_AIRSTRIP", 114),
    ("TXT_POWER", 159),
    ("TXT_ADVANCED_POWER", 160),
    ("TXT_HOSPITAL", 161),
    ("TXT_BARRACKS", 162),
    ("TXT_TANKER", 165),
    ("TXT_FIX_IT", 177),
    ("TXT_BIO_LAB", 174),
    ("TXT_HAND", 175),
    ("TXT_TEMPLE", 176),
    ("TXT_EYE", 91),
    ("TXT_CIVMISS", 154),
    ("TXT_CIV1", 118),
    ("TXT_CIV2", 119),
    ("TXT_CIV3", 120),
    ("TXT_CIV4", 121),
    ("TXT_CIV5", 122),
    ("TXT_CIV6", 123),
    ("TXT_CIV7", 124),
    ("TXT_CIV8", 125),
    ("TXT_CIV9", 126),
    ("TXT_CIV10", 127),
    ("TXT_CIV11", 128),
    ("TXT_CIV12", 129),
    ("TXT_CIV13", 130),
    ("TXT_CIV14", 131),
    ("TXT_CIV15", 132),
    ("TXT_CIV16", 133),
    ("TXT_CIV17", 134),
    ("TXT_CIV18", 135),
    ("TXT_PUMP", 164),
    ("TXT_CIV20", 136),
    ("TXT_CIV21", 137),
    ("TXT_CIV22", 138),
    ("TXT_CIV23", 139),
    ("TXT_CIV24", 140),
    ("TXT_CIV25", 141),
    ("TXT_CIV26", 142),
    ("TXT_CIV27", 143),
    ("TXT_CIV28", 144),
    ("TXT_CIV29", 145),
    ("TXT_CIV30", 146),
    ("TXT_CIV31", 147),
    ("TXT_CIV32", 148),
    ("TXT_CIV33", 149),
    ("TXT_CIV34", 150),
    ("TXT_CIV35", 151),
    ("TXT_CIV36", 152),
    ("TXT_CIV37", 153),
    ("TXT_SANDBAG_WALL", 166),
    ("TXT_CYCLONE_WALL", 167),
    ("TXT_BRICK_WALL", 168),
    ("TXT_BARBWIRE_WALL", 169),
    ("TXT_WOOD_WALL", 170),
];

/// The number of the string a type's displayed name is, from its
/// `full_name`.
pub fn type_name(full_name: &str) -> Option<usize> {
    TYPE_NAMES
        .iter()
        .find(|(name, _)| *name == full_name)
        .map(|&(_, n)| n)
}
