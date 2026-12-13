//! Read aloud, so far: the text from the top of the screen through Paradee, all files from the voice folder.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::OnceLock;

use eframe::egui;
use ort::environment::Environment;
use ort::session::Session;
use ort::value::Tensor;

use crate::db::Db;
use crate::g2p::{self, Json};

/// Samples per second of the model's audio.
const RATE: usize = 24_000;
/// Position of `bf_isabella` in the voice list of the model's `config.json`.
const VOICE: i64 = 1;
/// The files the voice needs in its folder.
pub const FILES: [&str; 5] = ["onnxruntime.dll", "paradee.onnx", "config.json", "gb_gold.json", "gb_silver.json"];
/// ONNX Runtime allows one environment per process: it is made once and kept.
static ENV: OnceLock<Environment> = OnceLock::new();

#[derive(Default)]
pub struct Voice {
    /// The folder the user chose; None: `tts` in the data folder.
    pub chosen: Option<PathBuf>,
    job: Option<Receiver<Result<(), String>>>,
}

impl Voice {
    pub fn folder(&self) -> PathBuf {
        self.chosen.clone().unwrap_or_else(|| Db::folder().join("tts"))
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Speaks the start of `text` on its own thread. A press while it runs does nothing.
    pub fn test(&mut self, ctx: &egui::Context, text: String) {
        if self.busy() {
            return;
        }
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        let folder = self.folder();
        std::thread::spawn(move || {
            let _ = send.send(speak(&folder, &text));
            ctx.request_repaint();
        });
        self.job = Some(receive);
    }

    /// The error of a finished attempt, once.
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

fn speak(folder: &Path, text: &str) -> Result<(), String> {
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
    let ids = g2p::ids(text, &words, &vocab);
    if ids.len() < 3 {
        return Err("no words to read here".to_owned());
    }
    let wave = synthesize(&dll, &model, ids)?;
    play(&wav(trim(&wave)))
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

fn synthesize(dll: &Path, model: &Path, input: Vec<i64>) -> Result<Vec<f32>, String> {
    let env = environment(dll)?;
    let mut builder = Session::builder(env).map_err(|e| e.to_string())?;
    let mut session = builder.commit_from_file(model).map_err(|e| e.to_string())?;
    let ids = Tensor::from_array(([1usize, input.len()], input)).map_err(|e| e.to_string())?;
    let speed = Tensor::from_array(([1usize], vec![1.0f32])).map_err(|e| e.to_string())?;
    let voice = Tensor::from_array(([1usize], vec![VOICE])).map_err(|e| e.to_string())?;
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

/// A 16-bit mono WAV file in memory.
fn wav(wave: &[f32]) -> Vec<u8> {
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
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    out
}

/// Plays a WAV held in memory and returns when it has ended.
#[cfg(windows)]
fn play(wav: &[u8]) -> Result<(), String> {
    #[link(name = "winmm")]
    extern "system" {
        fn PlaySoundW(sound: *const u8, module: *const core::ffi::c_void, flags: u32) -> i32;
    }
    const SND_NODEFAULT: u32 = 0x0002;
    const SND_MEMORY: u32 = 0x0004;
    // SAFETY: with SND_MEMORY the pointer is a whole WAV image; without SND_ASYNC the call ends before `wav` is dropped.
    let ok = unsafe { PlaySoundW(wav.as_ptr(), core::ptr::null(), SND_MEMORY | SND_NODEFAULT) };
    if ok == 0 {
        Err("Windows could not play the sound".to_owned())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn play(_wav: &[u8]) -> Result<(), String> {
    Err("sound output is built for Windows only".to_owned())
}
