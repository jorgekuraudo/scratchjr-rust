//! ScratchJr block language definitions.
//!
//! This module is deliberately UI-independent.  It mirrors the block table in
//! `src/editor/blocks/BlockSpecs.js` from the original ScratchJr implementation
//! and is the single source of truth for block metadata, defaults and palettes.

use serde_json::{json, Value};
use std::fmt;

/// Category colours from the original `settings.json` / `editor.css`.
pub const CATEGORY_COLORS: [&str; 6] = [
    "#FFE75A", "#4B8CC2", "#CD7CD1", "#48CC7E", "#FFBE57", "#D62222",
];

pub const CATEGORY_ICONS_ON: [&str; 6] = [
    "StartOn.svg",
    "MotionOn.svg",
    "LooksOn.svg",
    "SoundOn.svg",
    "FlowOn.svg",
    "StopOn.svg",
];
pub const CATEGORY_ICONS_OFF: [&str; 6] = [
    "StartOff.svg",
    "MotionOff.svg",
    "LooksOff.svg",
    "SoundOff.svg",
    "FlowOff.svg",
    "StopOff.svg",
];

/// The block palette contents copied from `BlockSpecs.setupPalettesDef()`.
/// `""` is the original `'space'` spacer.
pub const PALETTES: [&[&str]; 6] = [
    &["onflag", "onclick", "ontouch", "onmessage", "message"],
    &[
        "forward", "back", "up", "down", "right", "left", "hop", "home",
    ],
    &["say", "", "grow", "shrink", "same", "", "hide", "show"],
    &[],
    &["wait", "stopmine", "setspeed", "repeat"],
    &["endstack", "forever"],
];

pub const MESSAGE_COLORS: [&str; 6] = ["Orange", "Red", "Yellow", "Green", "Blue", "Purple"];

pub const SPEED_NAMES: [&str; 3] = ["speed0", "speed1", "speed2"];

/// Default speech-bubble text (`SAY_BLOCK_DEFAULT_ARGUMENT` in `en.json`).
pub const SAY_DEFAULT: &str = "hi";

/// Hop offsets copied from `Prims.hopList`.  Units are stage pixels / 5 per hop
/// step, matching the original.
pub const HOP_LIST: [f32; 11] = [
    -48.0, -30.0, -22.0, -14.0, -6.0, 0.0, 6.0, 14.0, 22.0, 30.0, 48.0,
];

/// Parameter editing style used to draw a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArgType {
    None,
    Number,
    Text,
    /// Image menu with named choices (`Orange`, `Red`, ...).
    MessageMenu,
    /// Image menu with numeric choices (`speed0`..`speed2`).
    SpeedMenu,
    /// Sound file name, or numeric index for recorded sounds.
    SoundName,
    RecordedSound,
    Page,
}

impl ArgType {
    pub fn has_editor(self) -> bool {
        !matches!(self, ArgType::None)
    }
}

/// Shape artwork family.  The UI layer maps this to the SVGs in
/// `assets/assets/blocks/`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Start,
    CmdYellow,
    CmdBlue,
    CmdPink,
    CmdLime,
    CmdOrange,
    EndShort,
    EndLong,
    Repeat,
}

impl Shape {
    /// Base SVG under `assets/assets/blocks/`.
    pub fn asset(self) -> &'static str {
        match self {
            Shape::Start => "start.svg",
            Shape::CmdYellow => "yellowCmd.svg",
            Shape::CmdBlue => "blueCmd.svg",
            Shape::CmdPink => "looks.svg",
            Shape::CmdLime => "sounds.svg",
            Shape::CmdOrange => "flow.svg",
            Shape::EndShort => "endshort.svg",
            Shape::EndLong => "endlong.svg",
            Shape::Repeat => "repeat.png",
        }
    }

    pub fn highlight(self) -> &'static str {
        match self {
            Shape::Start => "eh/startH.png",
            Shape::CmdYellow => "eh/yellowCmdH.png",
            Shape::CmdBlue => "eh/blueCmdH.png",
            Shape::CmdPink => "eh/looksH.png",
            Shape::CmdLime => "eh/soundsH.png",
            Shape::CmdOrange => "eh/flowH.png",
            Shape::EndShort => "eh/stopH.png",
            Shape::EndLong => "eh/stoplongH.png",
            Shape::Repeat => "eh/repeatH.png",
        }
    }

    pub fn shadow(self) -> &'static str {
        match self {
            Shape::Start => "shadowStart.svg",
            Shape::CmdYellow
            | Shape::CmdBlue
            | Shape::CmdPink
            | Shape::CmdLime
            | Shape::CmdOrange => "shadowCmd.svg",
            Shape::EndShort => "shadowEndShort.svg",
            Shape::EndLong => "shadowEndLong.svg",
            Shape::Repeat => "shadowRepeat.png",
        }
    }
}

/// Every programming block present in the ScratchJr free edition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(clippy::enum_variant_names)]
pub enum BlockKind {
    OnFlag,
    OnClick,
    OnTouch,
    OnMessage,
    Message,
    Repeat,
    Forward,
    Back,
    Up,
    Down,
    Right,
    Left,
    Home,
    Hop,
    Wait,
    SetSpeed,
    StopMine,
    Say,
    Show,
    Hide,
    Grow,
    Shrink,
    Same,
    PlaySnd,
    PlayUserSnd,
    EndStack,
    Forever,
    GotoPage,
    CaretStart,
    CaretEnd,
    CaretRepeat,
    CaretCmd,
}

impl BlockKind {
    pub const ALL: [BlockKind; 32] = [
        BlockKind::OnFlag,
        BlockKind::OnClick,
        BlockKind::OnTouch,
        BlockKind::OnMessage,
        BlockKind::Message,
        BlockKind::Repeat,
        BlockKind::Forward,
        BlockKind::Back,
        BlockKind::Up,
        BlockKind::Down,
        BlockKind::Right,
        BlockKind::Left,
        BlockKind::Home,
        BlockKind::Hop,
        BlockKind::Wait,
        BlockKind::SetSpeed,
        BlockKind::StopMine,
        BlockKind::Say,
        BlockKind::Show,
        BlockKind::Hide,
        BlockKind::Grow,
        BlockKind::Shrink,
        BlockKind::Same,
        BlockKind::PlaySnd,
        BlockKind::PlayUserSnd,
        BlockKind::EndStack,
        BlockKind::Forever,
        BlockKind::GotoPage,
        BlockKind::CaretStart,
        BlockKind::CaretEnd,
        BlockKind::CaretRepeat,
        BlockKind::CaretCmd,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            BlockKind::OnFlag => "onflag",
            BlockKind::OnClick => "onclick",
            BlockKind::OnTouch => "ontouch",
            BlockKind::OnMessage => "onmessage",
            BlockKind::Message => "message",
            BlockKind::Repeat => "repeat",
            BlockKind::Forward => "forward",
            BlockKind::Back => "back",
            BlockKind::Up => "up",
            BlockKind::Down => "down",
            BlockKind::Right => "right",
            BlockKind::Left => "left",
            BlockKind::Home => "home",
            BlockKind::Hop => "hop",
            BlockKind::Wait => "wait",
            BlockKind::SetSpeed => "setspeed",
            BlockKind::StopMine => "stopmine",
            BlockKind::Say => "say",
            BlockKind::Show => "show",
            BlockKind::Hide => "hide",
            BlockKind::Grow => "grow",
            BlockKind::Shrink => "shrink",
            BlockKind::Same => "same",
            BlockKind::PlaySnd => "playsnd",
            BlockKind::PlayUserSnd => "playusersnd",
            BlockKind::EndStack => "endstack",
            BlockKind::Forever => "forever",
            BlockKind::GotoPage => "gotopage",
            BlockKind::CaretStart => "caretstart",
            BlockKind::CaretEnd => "caretend",
            BlockKind::CaretRepeat => "caretrepeat",
            BlockKind::CaretCmd => "caretcmd",
        }
    }

    pub fn from_name(name: &str) -> Option<BlockKind> {
        BlockKind::ALL.iter().copied().find(|k| k.as_str() == name)
    }

    pub fn is_caret(self) -> bool {
        matches!(
            self,
            BlockKind::CaretStart
                | BlockKind::CaretEnd
                | BlockKind::CaretRepeat
                | BlockKind::CaretCmd
        )
    }

    pub fn is_start(self) -> bool {
        matches!(
            self,
            BlockKind::OnFlag | BlockKind::OnClick | BlockKind::OnTouch | BlockKind::OnMessage
        )
    }

    pub fn is_end(self) -> bool {
        matches!(
            self,
            BlockKind::EndStack | BlockKind::Forever | BlockKind::GotoPage
        )
    }

    pub fn is_cshape(self) -> bool {
        matches!(self, BlockKind::Repeat)
    }

    pub fn has_visual_arg(self) -> bool {
        self.arg_type() != ArgType::None
    }

    /// Argument type from the original `BlockSpecs.setupBlocksSpecs()` table.
    pub fn arg_type(self) -> ArgType {
        use BlockKind::*;
        match self {
            OnMessage | Message => ArgType::MessageMenu,
            Repeat | Forward | Back | Up | Down | Right | Left | Wait | Hop | Grow | Shrink => {
                ArgType::Number
            }
            SetSpeed => ArgType::SpeedMenu,
            Say => ArgType::Text,
            PlaySnd => ArgType::SoundName,
            PlayUserSnd => ArgType::RecordedSound,
            GotoPage => ArgType::Page,
            _ => ArgType::None,
        }
    }

    /// Default argument value from the block specs table.
    pub fn default_arg(self) -> Arg {
        use BlockKind::*;
        match self {
            OnMessage | Message => Arg::Str("Orange".into()),
            Repeat => Arg::Num(4.0),
            Forward | Back | Up | Down | Right | Left => Arg::Num(1.0),
            Home => Arg::Null,
            Hop | Grow | Shrink => Arg::Num(2.0),
            Wait => Arg::Num(10.0),
            SetSpeed => Arg::Num(1.0),
            Say => Arg::Str(SAY_DEFAULT.into()),
            PlaySnd => Arg::Str("pop.mp3".into()),
            PlayUserSnd => Arg::Str("1".into()),
            GotoPage => Arg::Str("2".into()),
            _ => Arg::Null,
        }
    }

    /// Inclusive numeric bounds from the specs table (`min`, `max`).
    pub fn bounds(self) -> Option<(f64, f64)> {
        use BlockKind::*;
        match self {
            Repeat => Some((0.0, 24.0)),
            Forward | Back => Some((-20.0, 20.0)),
            Up | Down | Hop => Some((-15.0, 15.0)),
            Right | Left => Some((-12.0, 12.0)),
            Wait => Some((0.0, 50.0)),
            Grow | Shrink => Some((-10.0, 10.0)),
            _ => None,
        }
    }

    pub fn shape(self) -> Shape {
        use BlockKind::*;
        match self {
            OnFlag | OnClick | OnTouch | OnMessage => Shape::Start,
            Message => Shape::CmdYellow,
            Repeat => Shape::Repeat,
            Forward | Back | Up | Down | Right | Left | Home | Hop => Shape::CmdBlue,
            Say | Show | Hide | Grow | Shrink | Same => Shape::CmdPink,
            PlaySnd | PlayUserSnd => Shape::CmdLime,
            Wait | SetSpeed | StopMine => Shape::CmdOrange,
            EndStack | Forever => Shape::EndShort,
            GotoPage => Shape::EndLong,
            CaretStart => Shape::Start,
            CaretEnd => Shape::EndShort,
            CaretRepeat => Shape::Repeat,
            CaretCmd => Shape::CmdYellow,
        }
    }

    /// Logical block size at scale 1.0, copied from `Block.getWidth/getHeight`.
    pub fn size(self) -> (f32, f32) {
        match self {
            BlockKind::Repeat => (176.0, 82.0),
            BlockKind::GotoPage => (86.0, 66.0),
            k if k.is_start() => (84.0, 66.0),
            _ => (76.0, 66.0),
        }
    }

    /// Icon overlay drawn on top of the shape in `assets/assets/blockicons/`.
    pub fn icon(self) -> Option<&'static str> {
        use BlockKind::*;
        Some(match self {
            OnFlag => "greenFlag.svg",
            OnClick => "OnTouch.svg",
            OnTouch => "Bump.svg",
            OnMessage => "LetterGet_Orange.svg", // replaced dynamically from arg
            Message => "LetterSend_Orange.svg",
            Repeat => "Repeat.svg",
            Forward => "Foward.svg",
            Back => "Back.svg",
            Up => "Up.svg",
            Down => "Down.svg",
            Right => "Right.svg",
            Left => "Left.svg",
            Home => "Home.svg",
            Hop => "Hop.svg",
            Wait => "Wait.svg",
            SetSpeed => "speed1.svg",
            StopMine => "Stop.svg",
            Say => "Say.svg",
            Show => "Appear.svg",
            Hide => "Disappear.svg",
            Grow => "Grow.svg",
            Shrink => "Shrink.svg",
            Same => "Reset.svg",
            PlaySnd => "Speaker.svg",
            PlayUserSnd => "Microphone.svg",
            Forever => "Forever.svg",
            EndStack | GotoPage | CaretStart | CaretEnd | CaretRepeat | CaretCmd => return None,
        })
    }

    /// Palette that owns this block, if any (used for category highlighting).
    pub fn category(self) -> Option<usize> {
        PALETTES.iter().position(|p| p.contains(&self.as_str()))
    }

    /// English accessibility description template, based on `BlockSpecs.blockDesc`.
    pub fn description(self) -> &'static str {
        use BlockKind::*;
        match self {
            OnFlag => "START ON GREEN FLAG",
            OnClick => "START ON TAP",
            OnTouch => "START ON BUMP",
            OnMessage => "START ON MESSAGE",
            Message => "SEND START MESSAGE",
            Repeat => "REPEAT",
            Forward => "MOVE RIGHT",
            Back => "MOVE LEFT",
            Up => "MOVE UP",
            Down => "MOVE DOWN",
            Right => "TURN RIGHT",
            Left => "TURN LEFT",
            Home => "GO HOME",
            Hop => "HOP",
            Wait => "WAIT",
            SetSpeed => "SET SPEED",
            StopMine => "STOP OTHER SCRIPTS",
            Say => "SAY",
            Show => "SHOW",
            Hide => "HIDE",
            Grow => "GROW",
            Shrink => "SHRINK",
            Same => "RESET SIZE",
            PlaySnd => "PLAY SOUND",
            PlayUserSnd => "PLAY RECORDED SOUND",
            EndStack => "END",
            Forever => "REPEAT FOREVER",
            GotoPage => "GO TO PAGE",
            CaretStart | CaretEnd | CaretRepeat | CaretCmd => "",
        }
    }
}

impl fmt::Display for BlockKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Block argument.  The original stores JSON numbers, strings and `"null"`.
#[derive(Clone, Debug, PartialEq)]
pub enum Arg {
    Null,
    Num(f64),
    Str(String),
}

impl Arg {
    pub fn as_string(&self) -> String {
        match self {
            Arg::Null => String::new(),
            Arg::Num(n) => {
                if n.fract() == 0.0 {
                    format!("{}", *n as i64)
                } else {
                    format!("{n}")
                }
            }
            Arg::Str(s) => s.clone(),
        }
    }

    /// Mimics JavaScript `Number(value)` for numeric block arguments.
    pub fn as_number(&self) -> f64 {
        match self {
            Arg::Null => 0.0,
            Arg::Num(n) => *n,
            Arg::Str(s) => s.trim().parse::<f64>().unwrap_or(f64::NAN),
        }
    }

    pub fn as_f32(&self) -> f32 {
        self.as_number() as f32
    }

    pub fn as_int(&self) -> Option<i64> {
        let n = self.as_number();
        if n.is_finite() {
            Some(n as i64)
        } else {
            None
        }
    }

    pub fn to_json(&self, has_arg: bool) -> Value {
        match self {
            Arg::Null => json!("null"),
            Arg::Num(n) => {
                if n.fract() == 0.0 && *n >= i64::MIN as f64 && *n <= i64::MAX as f64 {
                    json!(*n as i64)
                } else {
                    json!(n)
                }
            }
            Arg::Str(s) => {
                // Original `Project.encodeStrip`: falsy non-zero arguments
                // (notably empty strings) become the literal "null".
                if !has_arg || (s.is_empty()) {
                    json!("null")
                } else {
                    json!(s)
                }
            }
        }
    }

    pub fn from_json(v: &Value) -> Arg {
        match v {
            Value::Null => Arg::Null,
            Value::Number(n) => Arg::Num(n.as_f64().unwrap_or(0.0)),
            Value::String(s) => {
                if s == "null" {
                    Arg::Null
                } else {
                    Arg::Str(s.clone())
                }
            }
            Value::Bool(b) => Arg::Str(b.to_string()),
            _ => Arg::Str(v.to_string()),
        }
    }
}

/// A block in a script.  `inside` holds the body of a C-shaped `repeat`.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub kind: BlockKind,
    pub arg: Arg,
    pub dx: f32,
    pub dy: f32,
    pub inside: Vec<Block>,
}

impl Block {
    pub fn new(kind: BlockKind) -> Self {
        Self {
            kind,
            arg: kind.default_arg(),
            dx: 40.0,
            dy: 40.0,
            inside: Vec::new(),
        }
    }

    pub fn with_arg(kind: BlockKind, arg: Arg) -> Self {
        Self {
            kind,
            arg,
            dx: 40.0,
            dy: 40.0,
            inside: Vec::new(),
        }
    }

    /// Serialise as an entry of an original `scripts` array:
    /// `[blocktype, arg, dx, dy]` plus `[inside...]` for repeats.
    pub fn to_json(&self) -> Value {
        let mut arr = vec![
            json!(self.kind.as_str()),
            self.arg.to_json(self.kind.has_visual_arg()),
            json!(self.dx.round() as i64),
            json!(self.dy.round() as i64),
        ];
        if self.kind.is_cshape() {
            arr.push(Value::Array(
                self.inside.iter().map(Block::to_json).collect(),
            ));
        }
        Value::Array(arr)
    }

    pub fn from_json(v: &Value) -> Option<Block> {
        let arr = v.as_array()?;
        let name = arr.first()?.as_str()?;
        let mut kind = BlockKind::from_name(name)?;
        if kind == BlockKind::CaretRepeat {
            // Project.encodeStrip converts caretrepeat to repeat; be permissive.
            kind = BlockKind::Repeat;
        }
        let arg = arr.get(1).map(Arg::from_json).unwrap_or(Arg::Null);
        let dx = arr.get(2).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let dy = arr.get(3).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let inside = arr
            .get(4)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Block::from_json).collect())
            .unwrap_or_default();
        Some(Block {
            kind,
            arg,
            dx,
            dy,
            inside,
        })
    }
}

/// Top-level strip of blocks, stored as one element of a sprite's `scripts`.
pub type Script = Vec<Block>;

pub fn is_valid_message(value: &str) -> bool {
    MESSAGE_COLORS.contains(&value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_palette_block_is_a_real_block_and_has_a_shape() {
        for palette in PALETTES {
            for name in palette {
                if name.is_empty() {
                    continue;
                }
                let kind = BlockKind::from_name(name).expect(name);
                assert!(!kind.is_caret());
                let (w, h) = kind.size();
                assert!(w > 0.0 && h > 0.0);
            }
        }
    }

    #[test]
    fn repeat_roundtrip_keeps_body() {
        let mut r = Block::with_arg(BlockKind::Repeat, Arg::Num(8.0));
        r.dx = 356.0;
        r.dy = 27.0;
        r.inside
            .push(Block::with_arg(BlockKind::Grow, Arg::Num(2.0)));
        r.inside
            .push(Block::with_arg(BlockKind::Shrink, Arg::Num(2.0)));
        let json = r.to_json();
        let back = Block::from_json(&json).unwrap();
        assert_eq!(r, back);
    }

    #[test]
    fn zero_is_not_encoded_as_null() {
        assert_eq!(Arg::Num(0.0).to_json(true), json!(0));
        assert_eq!(Arg::Str(String::new()).to_json(true), json!("null"));
    }
}
