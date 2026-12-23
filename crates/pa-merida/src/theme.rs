//! Shared palette for the demo screens (ctrl-alt-d). Muted dark tones so all
//! demos read as one surface; every demo view takes its colors from here.

/// Screen and panel background.
pub const BG: u32 = 0x10_10_14;
/// Bar and header background, one step lighter than the screen.
pub const BAR: u32 = 0x16_16_1b;
/// Primary text.
pub const TEXT: u32 = 0xd8_d8_df;
/// Secondary text: hints, paths, badges.
pub const DIM: u32 = 0x9a_9a_a5;
/// Selection accent: selected row border, focused controls.
pub const ACCENT: u32 = 0x5a_8a_f0;
/// Links and link targets.
pub const LINK: u32 = 0x7a_b0_ff;
/// Selected row background.
pub const SEL: u32 = 0x2a_2a_36;
/// Hovered row background (only when not selected).
pub const HOVER: u32 = 0x1d_1d_26;
/// Tree indentation guide lines.
pub const GUIDE: u32 = 0x2a_2a_34;
/// Hairline borders between regions.
pub const BORDER: u32 = 0x26_26_2e;
/// Small chips (child counts) background.
pub const BADGE: u32 = 0x22_22_2c;
/// Link chip background.
pub const LINK_BG: u32 = 0x1c_2a_40;
// Kind colors: tree glyphs and scalar value text, muted.
pub const KIND_OBJECT: u32 = 0x7a_a8_e8;
pub const KIND_ARRAY: u32 = 0x6f_b8_9b;
pub const KIND_STRING: u32 = 0x9c_c8_78;
pub const KIND_NUMBER: u32 = 0xd8_a8_6f;
pub const KIND_BOOLEAN: u32 = 0xb8_8a_d8;
pub const KIND_NULL: u32 = 0x77_77_88;
