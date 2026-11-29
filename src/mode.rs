//! Working modes and the screens inside them. Replaces the old numeric tab index.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Build, Program, Show, Setup }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen { Stage, Patch, Looks, Cues, Pixels, Perform, Output, Midi, Remote }

// `label` and `screens` feed the mode rail that replaces the top navigation.
#[allow(dead_code)]
impl Mode {
    pub fn label(self) -> &'static str {
        match self { Mode::Build => "Build", Mode::Program => "Program", Mode::Show => "Show", Mode::Setup => "Setup" }
    }
    pub fn screens(self) -> &'static [Screen] {
        use Screen::*;
        match self { Mode::Build => &[Stage, Patch], Mode::Program => &[Looks, Cues, Pixels], Mode::Show => &[Perform], Mode::Setup => &[Output, Midi, Remote] }
    }
}

impl Screen {
    pub const ALL: [Screen; 9] = [Screen::Stage, Screen::Patch, Screen::Looks, Screen::Cues, Screen::Pixels, Screen::Perform, Screen::Output, Screen::Midi, Screen::Remote];
    pub fn mode(self) -> Mode {
        use Screen::*;
        match self { Stage | Patch => Mode::Build, Looks | Cues | Pixels => Mode::Program, Perform => Mode::Show, Output | Midi | Remote => Mode::Setup }
    }
    pub fn label(self) -> &'static str {
        use Screen::*;
        match self { Stage => "Stage", Patch => "Patch", Looks => "Looks", Cues => "Cues", Pixels => "Pixels", Perform => "Show", Output => "Output", Midi => "MIDI", Remote => "Remote" }
    }
    /// Screens that draw the 3D stage preview.
    pub fn has_stage(self) -> bool {
        matches!(self, Screen::Stage | Screen::Looks | Screen::Cues | Screen::Pixels | Screen::Perform)
    }
}

/// Resolves a screen from a new label, a mode name, or an old tab name (for `--tab`).
pub fn screen_from_name(name: &str) -> Option<Screen> {
    use Screen::*;
    let n = name.trim().to_ascii_lowercase();
    Some(match n.as_str() {
        "3d stage" | "stage" | "build" => Stage,
        "patch" => Patch,
        "scenes" | "looks" | "program" => Looks,
        "cues" => Cues,
        "pixels" => Pixels,
        "live" | "show" | "perform" => Perform,
        "outputs" | "output" | "setup" => Output,
        "midi" => Midi,
        "remote" => Remote,
        _ => return None,
    })
}
