//! Read aloud: the text from the top of the screen through Paradee, all files from the voice folder. The bar buttons and the
//! dialog that steer it are `bar.rs` and `readbox.rs`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;

use crate::db::Db;
use crate::g2p::{self, Json};
use crate::scroll::Glide;

/// Read aloud keeps the sentence this far down the view, as a share of its height (html `ttsScrollTo`: a quarter).
const READ_LINE: f32 = 0.25;
/// Samples per second of the model's audio.
const RATE: usize = 24_000;
/// A voice of the model: its position in the voice list of `config.json`, its name in the dialog, and the short form the bar
/// shows (html `shortVoice`: name cut to 3 letters + `..`, then gender and region).
pub struct Choice {
    pub id: i64,
    pub name: &'static str,
    pub short: &'static str,
}

/// `bf_isabella` only for now (user 2026-12-13); `af_heart` comes with its dictionaries.
pub const VOICES: [Choice; 1] = [Choice { id: 1, name: "Isabella (UK English, female)", short: "Isa.. (F, UK)" }];
/// What the dialog lets the user set (html `#rsp`, `#rvl`).
pub const SPEED: RangeInclusive<f32> = 0.5..=2.0;
pub const VOLUME: RangeInclusive<f32> = 0.0..=100.0;
/// Speed (the model's `speed` input) is read when a sentence is made, volume when its sound starts. Defaults: speed 1.0,
/// volume 10 % (html `DEF`, user 2026-12-13); the user's own values are kept in the database (`settings.rs`).
static SPEED_NOW: AtomicU32 = AtomicU32::new(1.0f32.to_bits());
static VOLUME_NOW: AtomicU32 = AtomicU32::new(10.0f32.to_bits());

pub fn speed() -> f32 {
    f32::from_bits(SPEED_NOW.load(Ordering::Relaxed))
}

pub fn volume() -> f32 {
    f32::from_bits(VOLUME_NOW.load(Ordering::Relaxed))
}

pub fn set_speed(value: f32) {
    SPEED_NOW.store(value.clamp(*SPEED.start(), *SPEED.end()).to_bits(), Ordering::Relaxed);
}

pub fn set_volume(value: f32) {
    VOLUME_NOW.store(value.clamp(*VOLUME.start(), *VOLUME.end()).to_bits(), Ordering::Relaxed);
}
/// The files the voice needs in its folder.
pub const FILES: [&str; 5] = ["onnxruntime.dll", "paradee.onnx", "config.json", "gb_gold.json", "gb_silver.json"];
/// ONNX Runtime allows one environment per process: it is made once and kept.
static ENV: OnceLock<Environment> = OnceLock::new();

/// What the controls tell the reading thread, and the sentence it is reading.
#[derive(Default)]
struct Control {
    stop: AtomicBool,
    paused: AtomicBool,
    /// Sentences to move by; 0: none.
    skip: AtomicIsize,
    /// The sentence being read: its block, its bytes in the block text, and whether the view may jump to it (the first
    /// one, or the one after Previous / Next).
    block: AtomicUsize,
    from: AtomicUsize,
    to: AtomicUsize,
    first: AtomicBool,
    /// Sentences announced so far.
    count: AtomicUsize,
}

/// A sentence the voice has begun. The view follows it (html `ttsScrollTo`). `far` and `jumped` are the view's own notes.
pub struct Reading {
    pub block: usize,
    pub from: usize,
    pub to: usize,
    pub first: bool,
    pub far: bool,
    pub jumped: bool,
}

#[derive(Default)]
pub struct Voice {
    /// The folder the user chose; None: `tts` in the data folder.
    pub chosen: Option<PathBuf>,
    /// The voice in use: its place in `VOICES`. A reading goes on with the voice it began with.
    pub pick: usize,
    job: Option<Receiver<Result<(), String>>>,
    control: Arc<Control>,
    /// The book being read.
    pub book: Option<String>,
    /// Sentences already handed out by `controls`.
    seen: usize,
}

impl Voice {
    pub fn folder(&self) -> PathBuf {
        self.chosen.clone().unwrap_or_else(|| Db::folder().join("tts"))
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn choice(&self) -> &'static Choice {
        &VOICES[self.pick.min(VOICES.len() - 1)]
    }

    /// Wheel over the voice box: down = the next voice (html `#tvb` wheel).
    pub fn step(&mut self, by: i32) {
        self.pick = (self.pick as i32 + by).clamp(0, VOICES.len() as i32 - 1) as usize;
    }

    pub fn paused(&self) -> bool {
        self.control.paused.load(Ordering::Relaxed)
    }

    /// The previous (-1) or the next (1) sentence.
    pub fn skip(&self, by: isize) {
        self.control.skip.store(by, Ordering::Relaxed);
    }

    pub fn toggle_pause(&self) {
        self.control.paused.fetch_xor(true, Ordering::Relaxed);
    }

    pub fn stop(&mut self) {
        self.control.stop.store(true, Ordering::Relaxed);
        self.job = None;
    }

    /// Reads `blocks` (block number, text) on its own thread, sentence after sentence.
    pub fn start(&mut self, ctx: &egui::Context, blocks: Vec<(usize, String)>) {
        self.stop();
        self.seen = 0;
        self.control = Arc::new(Control::default());
        let (send, receive) = mpsc::channel();
        let (ctx, folder, control, voice) = (ctx.clone(), self.folder(), self.control.clone(), self.choice().id);
        std::thread::spawn(move || {
            let _ = send.send(read_aloud(&folder, voice, &blocks, &control, &ctx));
            ctx.request_repaint();
        });
        self.job = Some(receive);
    }

    /// The sentence the voice has begun, once, when it is a new one.
    pub fn announce(&mut self) -> Option<Reading> {
        if !self.busy() {
            return None;
        }
        let count = self.control.count.load(Ordering::Acquire);
        if count == self.seen {
            return None;
        }
        self.seen = count;
        let c = &self.control;
        Some(Reading {
            block: c.block.load(Ordering::Relaxed),
            from: c.from.load(Ordering::Relaxed),
            to: c.to.load(Ordering::Relaxed),
            first: c.first.load(Ordering::Relaxed),
            far: false,
            jumped: false,
        })
    }

    /// The error of a finished reading, once.
    pub fn poll(&mut self) -> Option<String> {
        let done = match self.job.as_ref()?.try_recv() {
            Ok(done) => done,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Err("the voice engine stopped".to_owned()),
        };
        self.job = None;
        done.err().map(|e| format!("Read aloud: {e}"))
    }
}

/// Read aloud, html `ttsScrollTo`: brings the sentence in `reading` into place. `spot`: its top and bottom on screen, if its
/// block is laid out. It is kept a quarter of the way down the view. Text above that line is left alone, and so is a sentence the
/// reader scrolled away from (`seen`: the last one was on screen). `offset`: the view's scroll offset, `top`: first block on screen.
pub fn place(reading: &mut Option<Reading>, seen: &mut bool, spot: Option<(f32, f32)>, view: egui::Rect, offset: f32, top: usize, glide: &mut Glide) {
    let shown = spot.filter(|(a, b)| *b > view.top() && *a < view.bottom());
    let Some((block, first)) = reading.as_ref().map(|r| (r.block, r.first)) else {
        *seen = shown.is_some();
        return;
    };
    match spot {
        Some((a, b)) => {
            let line = view.top() + view.height() * READ_LINE;
            // The first sentence, or one after Previous / Next, only comes into view if it is not.
            let stay = if first { shown.is_some() } else { a <= line + 6.0 && b <= view.bottom() - 8.0 };
            if !stay {
                glide.to(offset + a - line);
            }
            *reading = None;
        }
        // Far above the view: the reader went past it.
        None if block < top => *reading = None,
        // Far below: it is brought to the top first, next frame.
        None => {
            if let Some(r) = reading.as_mut() {
                r.far = true;
            }
        }
    }
}

/// Cuts a block at sentence ends; a long sentence also at a comma or a space.
fn sentences(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut end_mark) = (0, false);
    for (i, ch) in text.char_indices() {
        let long = i - start;
        if ch.is_whitespace() && (end_mark || long > 250 || (long > 150 && text[..i].ends_with(','))) {
            out.push(&text[start..i]);
            start = i;
        }
        // A closing quote or bracket keeps the sentence end before it.
        end_mark = matches!(ch, '.' | '!' | '?' | '\u{2026}') || (end_mark && matches!(ch, '"' | '\'' | ')' | '\u{201D}' | '\u{2019}'));
    }
    out.push(&text[start..]);
    out.retain(|s| s.chars().any(char::is_alphabetic));
    out
}

fn read_aloud(folder: &Path, voice: i64, blocks: &[(usize, String)], control: &Control, ctx: &egui::Context) -> Result<(), String> {
    let files = FILES.map(|name| folder.join(name));
    for file in &files {
        if !file.is_file() {
            return Err(format!("file not found: {}", file.display()));
        }
    }
    let [dll, model, config, gold, silver] = files;
    let read = |file: &Path| std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()));
    let mut words = HashMap::new();
    g2p::add_words(&mut words, &read(&gold)?);
    g2p::add_words(&mut words, &read(&silver)?);
    let Json::Obj(mut config) = g2p::parse(&mut read(&config)?.chars().peekable(), 0) else { return Err("config.json is not readable".to_owned()) };
    let Some(Json::Obj(vocab)) = config.remove("vocab") else { return Err("config.json has no vocab".to_owned()) };
    let env = environment(&dll)?;
    let mut builder = Session::builder(env).map_err(|e| e.to_string())?;
    let mut session = builder.commit_from_file(&model).map_err(|e| e.to_string())?;
    // Each sentence with its place in the block text, in bytes.
    let list: Vec<(usize, &str, usize)> = blocks
        .iter()
        .flat_map(|(n, text)| {
            let base = text.as_ptr() as usize;
            sentences(text).into_iter().map(move |s| (*n, s, s.as_ptr() as usize - base))
        })
        .collect();
    let stopped = || control.stop.load(Ordering::Relaxed);
    let mut at = 0;
    let mut first = true;
    while let Some(&(block, text, offset)) = list.get(at) {
        if stopped() {
            break;
        }
        let ids = g2p::ids(text, &words, &vocab);
        if ids.len() > 2 {
            let wave = synthesize(&mut session, ids, voice, speed())?;
            let samples = trim(&wave);
            let length = Duration::from_millis((samples.len() * 1000 / RATE) as u64 + 250);
            // Made when the sound starts, so that it has the volume the user has set then. Kept until `silence`.
            let mut sound: Vec<u8>;
            // The view follows when the sound starts, not while it is made.
            control.block.store(block, Ordering::Relaxed);
            control.from.store(offset, Ordering::Relaxed);
            control.to.store(offset + text.len(), Ordering::Relaxed);
            control.first.store(first, Ordering::Relaxed);
            control.count.fetch_add(1, Ordering::Release);
            ctx.request_repaint();
            first = false;
            let mut began: Option<Instant> = None;
            while !stopped() && control.skip.load(Ordering::Relaxed) == 0 {
                if control.paused.load(Ordering::Relaxed) {
                    // Play again starts the sentence from its beginning.
                    if began.take().is_some() {
                        silence();
                    }
                } else if let Some(t) = began {
                    if t.elapsed() >= length {
                        break;
                    }
                } else {
                    sound = wav(samples, volume() / 100.0);
                    play(&sound)?;
                    began = Some(Instant::now());
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            // Before `sound` is dropped.
            silence();
        }
        at = match control.skip.swap(0, Ordering::Relaxed) {
            0 => at + 1,
            by => {
                first = true;
                at.saturating_add_signed(by)
            }
        };
    }
    Ok(())
}

/// The runtime of the first folder used stays loaded until the app closes.
fn environment(dll: &Path) -> Result<&'static Environment, String> {
    if let Some(env) = ENV.get() {
        return Ok(env);
    }
    // Loaded by full path, so that an older copy in the Windows folder is never picked up.
    let env = ort::init_from(dll).map_err(|e| e.to_string())?.build().map_err(|e| e.to_string())?;
    Ok(ENV.get_or_init(|| env))
}

fn synthesize(session: &mut Session, input: Vec<i64>, voice: i64, speed: f32) -> Result<Vec<f32>, String> {
    let ids = Tensor::from_array(([1usize, input.len()], input)).map_err(|e| e.to_string())?;
    let speed = Tensor::from_array(([1usize], vec![speed])).map_err(|e| e.to_string())?;
    let voice = Tensor::from_array(([1usize], vec![voice])).map_err(|e| e.to_string())?;
    let out = session.run(ort::inputs!["input_ids" => ids, "speed" => speed, "voice" => voice]).map_err(|e| e.to_string())?;
    let (_, wave) = out["waveform"].try_extract_tensor::<f32>().map_err(|e| e.to_string())?;
    Ok(wave.to_vec())
}

/// Cuts the model's own silence, keeping 40 ms before the first sound and 120 ms after the last.
fn trim(wave: &[f32]) -> &[f32] {
    let loud = |s: &f32| s.abs() >= 0.01;
    let (Some(first), Some(last)) = (wave.iter().position(loud), wave.iter().rposition(loud)) else { return wave };
    let start = first.saturating_sub(RATE * 40 / 1000);
    let end = (last + 1 + RATE * 120 / 1000).min(wave.len());
    &wave[start..end]
}

/// A 16-bit mono WAV file in memory. `gain`: 1.0 = as the model made it.
fn wav(wave: &[f32], gain: f32) -> Vec<u8> {
    let size = (wave.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + wave.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + size).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&(RATE as u32).to_le_bytes());
    out.extend_from_slice(&(RATE as u32 * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&size.to_le_bytes());
    for s in wave {
        out.extend_from_slice(&(((s * gain).clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

#[cfg(windows)]
#[link(name = "winmm")]
extern "system" {
    fn PlaySoundW(sound: *const u8, module: *const core::ffi::c_void, flags: u32) -> i32;
}

/// Starts a WAV held in memory. The caller keeps it alive until `silence`.
#[cfg(windows)]
fn play(wav: &[u8]) -> Result<(), String> {
    const SND_ASYNC: u32 = 0x0001;
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_MEMORY: u32 = 0x0004;
    // SAFETY: the pointer is a whole WAV image that lives until the sound is stopped.
    let ok = unsafe { PlaySoundW(wav.as_ptr(), core::ptr::null(), SND_ASYNC | SND_MEMORY | SND_NODEFAULT) };
    if ok == 0 {
        Err("Windows could not play the sound".to_owned())
    } else {
        Ok(())
    }
}

#[cfg(windows)]
fn silence() {
    // SAFETY: a null sound stops the one that plays.
    unsafe { PlaySoundW(core::ptr::null(), core::ptr::null(), 0) };
}

#[cfg(not(windows))]
fn play(_wav: &[u8]) -> Result<(), String> {
    Err("sound output is built for Windows only".to_owned())
}

#[cfg(not(windows))]
fn silence() {}
