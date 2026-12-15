//! Keyboard shortcuts: every action has one key, or a modifier and a key (`Ctrl+T`). The user
//! changes them in the settings window (`prefs.rs`); they are kept in the database (`settings.rs`).
//! Fixed: `Esc` (it leaves the key editor and closes panels).

use std::sync::{Mutex, MutexGuard};

use eframe::egui::{self, Key};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Contents,
    Bookmark,
    Search,
    NextHit,
    PrevHit,
    Define,
    AddWord,
    LlmPrompt,
    ReadAloud,
    StopReading,
    PrevSentence,
    NextSentence,
    Back,
    Recents,
    Fullscreen,
    Quit,
    Settings,
}

pub const COUNT: usize = 17;

/// In the order of the key editor; the position of an action is its number (`as usize`).
pub const ALL: [Action; COUNT] = [
    Action::Contents,
    Action::Bookmark,
    Action::Search,
    Action::NextHit,
    Action::PrevHit,
    Action::Define,
    Action::AddWord,
    Action::LlmPrompt,
    Action::ReadAloud,
    Action::StopReading,
    Action::PrevSentence,
    Action::NextSentence,
    Action::Back,
    Action::Recents,
    Action::Fullscreen,
    Action::Quit,
    Action::Settings,
];

impl Action {
    pub fn label(self) -> &'static str {
        match self {
            Action::Contents => "Contents",
            Action::Bookmark => "Bookmark",
            Action::Search => "Search",
            Action::NextHit => "Next hit",
            Action::PrevHit => "Previous hit",
            Action::Define => "Define selected word",
            Action::AddWord => "Add to pronunciation, copy word",
            Action::LlmPrompt => "Copy LLM prompt",
            Action::ReadAloud => "Read aloud, pause",
            Action::StopReading => "Stop reading",
            Action::PrevSentence => "Previous sentence",
            Action::NextSentence => "Next sentence",
            Action::Back => "Back",
            Action::Recents => "Recent books",
            Action::Fullscreen => "Fullscreen",
            Action::Quit => "Quit",
            Action::Settings => "Settings",
        }
    }

    /// Name of the setting in the database.
    pub fn db_key(self) -> &'static str {
        match self {
            Action::Contents => "key_contents",
            Action::Bookmark => "key_bookmark",
            Action::Search => "key_search",
            Action::NextHit => "key_next_hit",
            Action::PrevHit => "key_prev_hit",
            Action::Define => "key_define",
            Action::AddWord => "key_add_word",
            Action::LlmPrompt => "key_llm_prompt",
            Action::ReadAloud => "key_read",
            Action::StopReading => "key_stop_reading",
            Action::PrevSentence => "key_prev_sentence",
            Action::NextSentence => "key_next_sentence",
            Action::Back => "key_back",
            Action::Recents => "key_recents",
            Action::Fullscreen => "key_fullscreen",
            Action::Quit => "key_quit",
            Action::Settings => "key_settings",
        }
    }
}

/// A key with the modifiers that must be held. Shift is left out for keys that are a symbol (`/`, `?`): some layouts
/// need Shift to type them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Binding {
    pub key: Key,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

const fn plain(key: Key) -> Binding {
    Binding { key, ctrl: false, alt: false, shift: false }
}

/// By action number.
const DEFAULTS: [Binding; COUNT] = [
    plain(Key::T),
    plain(Key::M),
    plain(Key::Slash),
    plain(Key::N),
    Binding { key: Key::N, ctrl: false, alt: false, shift: true },
    plain(Key::D),
    plain(Key::P),
    plain(Key::L),
    plain(Key::R),
    Binding { key: Key::R, ctrl: false, alt: false, shift: true },
    plain(Key::OpenBracket),
    plain(Key::CloseBracket),
    plain(Key::B),
    plain(Key::O),
    plain(Key::F),
    plain(Key::Q),
    plain(Key::Questionmark),
];

static TABLE: Mutex<[Binding; COUNT]> = Mutex::new(DEFAULTS);

fn table() -> MutexGuard<'static, [Binding; COUNT]> {
    TABLE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn get(action: Action) -> Binding {
    table()[action as usize]
}

pub fn set(action: Action, binding: Binding) {
    table()[action as usize] = binding;
}

pub fn reset() {
    *table() = DEFAULTS;
}

/// A single ASCII character that is not a letter or digit.
fn is_symbol(key: Key) -> bool {
    let name = key.symbol_or_name();
    name.len() == 1 && !name.as_bytes()[0].is_ascii_alphanumeric()
}

/// The binding for a key press seen with these modifiers.
pub fn from_press(key: Key, modifiers: egui::Modifiers) -> Binding {
    Binding { key, ctrl: modifiers.ctrl, alt: modifiers.alt, shift: modifiers.shift && !is_symbol(key) }
}

/// The action's key was pressed this frame.
pub fn pressed(input: &egui::InputState, action: Action) -> bool {
    let binding = get(action);
    input.key_pressed(binding.key) && from_press(binding.key, input.modifiers) == binding
}

/// The action that already has this binding, other than `except`.
pub fn conflict(binding: Binding, except: Action) -> Option<Action> {
    ALL.iter().copied().find(|a| *a != except && get(*a) == binding)
}

/// As shown to the user: `Ctrl + Shift + N`.
pub fn text(binding: Binding) -> String {
    let mut s = String::new();
    for (on, name) in [(binding.ctrl, "Ctrl + "), (binding.alt, "Alt + "), (binding.shift, "Shift + ")] {
        if on {
            s.push_str(name);
        }
    }
    s.push_str(binding.key.symbol_or_name());
    s
}

/// As kept in the database: `Ctrl+Shift+N`, key names as egui spells them (`Slash`, `Questionmark`).
pub fn encode(binding: Binding) -> String {
    let mut s = String::new();
    for (on, name) in [(binding.ctrl, "Ctrl+"), (binding.alt, "Alt+"), (binding.shift, "Shift+")] {
        if on {
            s.push_str(name);
        }
    }
    s.push_str(binding.key.name());
    s
}

pub fn decode(text: &str) -> Option<Binding> {
    let (mut ctrl, mut alt, mut shift, mut key) = (false, false, false, None);
    for part in text.split('+') {
        match part {
            "Ctrl" => ctrl = true,
            "Alt" => alt = true,
            "Shift" => shift = true,
            name => {
                if key.is_some() {
                    return None;
                }
                key = Some(Key::from_name(name)?);
            }
        }
    }
    let key = key?;
    Some(Binding { key, ctrl, alt, shift: shift && !is_symbol(key) })
}

/// Sets every binding from the database (`read`: the stored text of a setting). A binding that cannot be read keeps
/// its default. Two actions on one key (the database was edited by hand): all defaults.
pub fn load(read: impl Fn(&str) -> Option<String>) {
    let mut next = DEFAULTS;
    for action in ALL {
        if let Some(binding) = read(action.db_key()).and_then(|s| decode(&s)) {
            next[action as usize] = binding;
        }
    }
    // `P` and `L` are newer than the other actions: a user who gave one of them to another action before keeps that, and the
    // new one moves.
    for new in [Action::AddWord, Action::LlmPrompt] {
        let at = new as usize;
        if read(new.db_key()).is_none() && ALL.iter().any(|&a| a != new && next[a as usize] == next[at]) {
            next[at] = Binding { ctrl: true, ..next[at] };
        }
    }
    let clash = (1..COUNT).any(|i| next[..i].contains(&next[i]));
    *table() = if clash { DEFAULTS } else { next };
}
