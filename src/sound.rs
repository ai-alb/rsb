//! Sound output of read aloud: a WAV in memory, played by Windows.

use std::sync::{Mutex, MutexGuard};

use crate::voice::RATE;

/// Where the sound that Windows plays now starts in memory; 0: none. Two voices run at times (the reading, and the sample
/// of the pronunciation list), and the end of one must not silence the other.
static NOW: Mutex<usize> = Mutex::new(0);

fn now() -> MutexGuard<'static, usize> {
    NOW.lock().unwrap_or_else(|e| e.into_inner())
}

/// The WAV that Windows plays from. If it is the one that plays, it is silenced before the memory goes, on every way out.
pub struct Playing(pub Vec<u8>);

impl Drop for Playing {
    fn drop(&mut self) {
        let mut now = now();
        if *now == self.0.as_ptr() as usize {
            stop();
            *now = 0;
        }
    }
}

/// A 16-bit mono WAV file in memory. `gain`: 1.0 = as the model made it.
pub fn wav(wave: &[f32], gain: f32) -> Vec<u8> {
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
fn start(wav: &[u8]) -> Result<(), String> {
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
fn stop() {
    // SAFETY: a null sound stops the one that plays.
    unsafe { PlaySoundW(core::ptr::null(), core::ptr::null(), 0) };
}

#[cfg(not(windows))]
fn start(_wav: &[u8]) -> Result<(), String> {
    Err("sound output is built for Windows only".to_owned())
}

#[cfg(not(windows))]
fn stop() {}

/// Starts a WAV held in memory, in place of the one that plays. The caller keeps it alive until it is dropped as `Playing`.
pub fn play(wav: &[u8]) -> Result<(), String> {
    let mut now = now();
    start(wav)?;
    *now = wav.as_ptr() as usize;
    Ok(())
}

pub fn silence() {
    let mut now = now();
    stop();
    *now = 0;
}
