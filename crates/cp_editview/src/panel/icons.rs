//! Les icones du panneau et de la barre (des traits, sur une grille de 24).

use cp_roll::make::Tool;

use super::Sec;

pub const PIN: &str = "M12 17v5M9 10.8a2 2 0 0 1-1.1 1.8l-1.8.9A2 2 0 0 0 5 15.2V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.8a2 2 0 0 0-1.1-1.7l-1.8-.9A2 2 0 0 1 15 10.8V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z";
pub const LOCK: &str = "M5 11h14a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2zM7 11V7a5 5 0 0 1 10 0v4";
pub const OPEN: &str = "M5 11h14a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2zM7 11V7a5 5 0 0 1 9.9-1";
pub const DICE: &str = "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM8.5 8.5h.01M15.5 8.5h.01M12 12h.01M8.5 15.5h.01M15.5 15.5h.01";
pub const MAGNET: &str = "M12 15l4 4M2.4 10.6a1.2 1.2 0 0 0 0 1.7l2.3 2.3a1.2 1.2 0 0 0 1.7 0l6-6a1 1 0 1 1 3 3l-6 6a1.2 1.2 0 0 0 0 1.7l2.3 2.3a1.2 1.2 0 0 0 1.7 0l6.4-6.4A1 1 0 0 0 8.7 4.3zM5 8l4 4";
pub const LOCATE: &str = "M2 12h3M19 12h3M12 2v3M12 19v3M19 12a7 7 0 1 1-14 0 7 7 0 0 1 14 0zM14.5 12a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0z";
pub const EYE: &str =
    "M2 12a10.7 10.7 0 0 1 20 0 10.7 10.7 0 0 1-20 0M15 12a3 3 0 1 1-6 0 3 3 0 0 1 6 0z";
pub const LOOP: &str =
    "M17 2l4 4-4 4M3 11v-1a4 4 0 0 1 4-4h14M7 22l-4-4 4-4M21 13v1a4 4 0 0 1-4 4H3";
pub const REVERSE: &str = "M8 3L4 7l4 4M4 7h16M16 21l4-4-4-4M20 17H4";
pub const NORMALIZE: &str = "M12 2v20M8 18l4 4 4-4M8 6l4-4 4 4";
pub const POWER: &str = "M12 2v10M18.4 6.6a9 9 0 1 1-12.8 0";
pub const CHECK: &str = "M20 6L9 17l-5-5";
pub const DOWN: &str = "M12 4v12M6 11l6 6 6-6M5 21h14";
pub const TRASH: &str = "M3 6h18M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2M10 11v6M14 11v6";
pub const MUTE: &str = "M11 5L6 9H3v6h3l5 4zM22 9l-6 6M16 9l6 6";
pub const SPLIT: &str = "M12 3v18M3 8h5v8H3M21 8h-5v8h5";
pub const GLUE: &str = "M3 8h7v8H3zM14 8h7v8h-7zM10 12h4";
/// Le chevron d'un menu, et les transports (des formes pleines).
pub const CHEVRON: &str = "M4 8l8 8 8-8";
pub const PLAY: &str = "M7 4l13 8-13 8z";
pub const STOP: &str = "M5 5h14v14H5z";

/// Les sens d'un arpege (en montant, en descendant, les deux, au hasard).
pub const ARP: [&str; 4] = [
    "M4 20h4v-5h4v-5h4V5h4",
    "M4 5h4v5h4v5h4v5h4",
    "M3 19h3v-6h4V6h4v7h4v6h3",
    "M3 14h4V7h4v10h4v-6h3V5h3",
];
/// Ceux d'un gratte : le bras descend (du grave a l'aigu), monte, un sur deux.
pub const STRUM: [&str; 3] = [
    "M4 5l16 14M20 19h-7M20 19v-7",
    "M4 19L20 5M20 5h-7M20 5v7",
    "M3 17L9 6l6 11 6-11",
];

pub fn section(s: Sec) -> &'static str {
    match s {
        Sec::Clip => {
            "M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM3 10h18M8 14.5h5"
        }
        Sec::Feel => "M2 12c2.5-7 5-7 7.5 0s5 7 7.5 0c1.3-3.5 2.7-5 5-5",
        Sec::Notes => {
            "M9 18V5l12-2v13M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0zM21 16a3 3 0 1 1-6 0 3 3 0 0 1 6 0z"
        }
        Sec::Time => {
            "M12 11.4V9.1M12 17l6.6-6.6M15 5.7L14.8 5a3 3 0 0 0-5.6 0L4.4 19.7a1 1 0 0 0 1 1.3h13.2a1 1 0 0 0 1-1.3L18.5 16.2"
        }
        Sec::Make => {
            "M15 4V2M15 16v-2M8 9h2M20 9h2M17.8 11.8L19 13M15 9h.01M17.8 6.2L19 5M3 21l9-9M12.2 6.2L11 5"
        }
        Sec::Sound => "M11 5L6 9H3v6h3l5 4zM16 9a5 5 0 0 1 0 6M19.4 18.4a9 9 0 0 0 0-12.8",
        Sec::Amp => "M2 20L7 4l4 7h6l5 9",
        // Un tambour et ses baguettes.
        Sec::Beats => {
            "M2 3l8 5.5M22 3l-8 5.5M22 10.5a10 4.5 0 1 1-20 0 10 4.5 0 0 1 20 0zM2 10.5v6.5a10 4.5 0 0 0 20 0v-6.5M7.5 14.5v6.4M16.5 14.5v6.4"
        }
    }
}

/// Ce que fait un outil de MAKE (l'infobulle).
pub fn tool_tip(t: Tool) -> &'static str {
    match t {
        Tool::Chord => "A chord on each note",
        Tool::Arp => "Play the chords note by note",
        Tool::Euclid => "Spread hits as evenly as possible",
        Tool::Strum => "Spread each chord in time, like a guitar",
        Tool::Chop => "Cut each note into equal pieces",
        Tool::Ramp => "Louder or softer along the way",
    }
}
