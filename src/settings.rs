//! Settings the user changes by hand (text size, contents panel width): kept in the database.

use std::path::PathBuf;
use std::time::Instant;

use crate::{keys, library, look, voice, App, SAVE_EVERY, SIZE_RANGE};

const SIZE: &str = "size";
const PANEL_WIDTH: &str = "panel_width";
const SHELF_GRID: &str = "shelf_grid";
const SHELF_SCALE: &str = "shelf_scale";
const VOICE_FOLDER: &str = "tts_dir";
const VOICE_SPEED: &str = "tts_speed";
const VOICE_VOLUME: &str = "tts_volume";
const VOICE_HIGHLIGHT: &str = "tts_highlight";

/// Text size, contents width, display settings, library view (grid, cover size), read aloud (speed, volume).
type Values = (f32, Option<f32>, [f32; look::COUNT], (bool, f32), (f32, f32, usize));

/// The settings as last written, and when.
#[derive(Default)]
pub struct Stored {
    values: Values,
    at: Option<Instant>,
}

impl App {
    pub fn load_settings(&mut self) {
        let Some(db) = &self.db else { return };
        let number = |key| db.setting(key).map(|v| v.and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()));
        match number(SIZE).and_then(|size| Ok((size, number(PANEL_WIDTH)?))) {
            Ok((size, width)) => {
                if let Some(size) = size {
                    self.size = size.clamp(*SIZE_RANGE.start(), *SIZE_RANGE.end());
                }
                // 0: the default width (written by the reset).
                self.sidebar.width = width.filter(|w| *w > 0.0);
            }
            Err(e) => self.message = Some((format!("Cannot read the settings: {e}"), Instant::now())),
        }
        for (i, key) in look::KEYS.iter().enumerate() {
            match number(*key) {
                Ok(Some(v)) => look::set(i, v),
                Ok(None) => {}
                Err(e) => self.message = Some((format!("Cannot read the settings: {e}"), Instant::now())),
            }
        }
        if let Ok(Some(v)) = db.setting(SHELF_GRID) {
            self.recents.grid = v == "1";
        }
        if let Ok(Some(v)) = db.setting(SHELF_SCALE) {
            if let Some(v) = v.parse::<f32>().ok().filter(|v| v.is_finite()) {
                self.recents.scale = v.clamp(*library::SCALE.start(), *library::SCALE.end());
            }
        }
        if let Ok(Some(v)) = db.setting(VOICE_FOLDER) {
            // Empty: the default folder.
            self.voice.chosen = Some(v).filter(|v| !v.is_empty()).map(PathBuf::from);
        }
        if let Ok(Some(v)) = number(VOICE_SPEED) {
            voice::set_speed(v);
        }
        if let Ok(Some(v)) = number(VOICE_VOLUME) {
            voice::set_volume(v);
        }
        if let Ok(Some(v)) = db.setting(VOICE_HIGHLIGHT) {
            if let Ok(i) = v.parse::<usize>() {
                voice::set_highlight(i);
            }
        }
        keys::load(|key| db.setting(key).ok().flatten());
        self.stored.values = self.snapshot();
    }

    /// Writes every key binding (the user changed one, or reset them).
    pub fn save_keys(&mut self) {
        let Some(db) = &self.db else { return };
        let done = db.batch(|db| keys::ALL.iter().try_for_each(|a| db.set_setting(a.db_key(), &keys::encode(keys::get(*a)))));
        if let Err(e) = done {
            self.message = Some((format!("Cannot save the keys: {e}"), Instant::now()));
        }
    }

    /// Asks for the folder that holds the voice files.
    pub fn choose_voice_folder(&mut self) {
        let Some(folder) = rfd::FileDialog::new().set_directory(self.voice.folder()).pick_folder() else { return };
        let missing: Vec<&str> = voice::FILES.into_iter().filter(|name| !folder.join(name).is_file()).collect();
        if !missing.is_empty() {
            self.message = Some((format!("Not in that folder: {}", missing.join(", ")), Instant::now()));
        }
        self.set_voice_folder(Some(folder));
    }

    /// None: back to the default folder. Written at once.
    pub fn set_voice_folder(&mut self, folder: Option<PathBuf>) {
        self.voice.chosen = folder;
        let Some(db) = &self.db else { return };
        let value = self.voice.chosen.as_ref().map_or_else(String::new, |f| f.to_string_lossy().into_owned());
        if let Err(e) = db.set_setting(VOICE_FOLDER, &value) {
            self.message = Some((format!("Cannot save the voice folder: {e}"), Instant::now()));
        }
    }

    fn snapshot(&self) -> Values {
        (self.size, self.sidebar.width, look::snapshot(), (self.recents.grid, self.recents.scale), (voice::speed(), voice::volume(), voice::highlight()))
    }

    /// Writes the settings if one changed.
    pub fn save_settings(&mut self) {
        let now = self.snapshot();
        if now == self.stored.values {
            return;
        }
        let Some(db) = &self.db else { return };
        let done = db.batch(|db| {
            db.set_setting(SIZE, &now.0.to_string())?;
            db.set_setting(PANEL_WIDTH, &now.1.unwrap_or(0.0).to_string())?;
            db.set_setting(SHELF_GRID, if (now.3).0 { "1" } else { "0" })?;
            db.set_setting(SHELF_SCALE, &(now.3).1.to_string())?;
            db.set_setting(VOICE_SPEED, &(now.4).0.to_string())?;
            db.set_setting(VOICE_VOLUME, &(now.4).1.to_string())?;
            db.set_setting(VOICE_HIGHLIGHT, &(now.4).2.to_string())?;
            for (key, v) in look::KEYS.iter().zip(now.2) {
                db.set_setting(key, &v.to_string())?;
            }
            Ok(())
        });
        // A write that failed is tried again after `SAVE_EVERY` (R38): the values as last written stay.
        if let Err(e) = done {
            self.message = Some((format!("Cannot save the settings: {e}"), Instant::now()));
            self.stored.at = Some(Instant::now());
            return;
        }
        self.stored = Stored { values: now, at: Some(Instant::now()) };
    }

    /// Once per frame: a change is written at most every `SAVE_EVERY` (zooming and dragging change it often).
    pub fn keep_settings(&mut self, ctx: &eframe::egui::Context) {
        if self.snapshot() == self.stored.values {
            return;
        }
        let wait = self.stored.at.map_or(std::time::Duration::ZERO, |t| SAVE_EVERY.saturating_sub(t.elapsed()));
        if wait.is_zero() {
            self.save_settings();
        } else {
            ctx.request_repaint_after(wait);
        }
    }
}
