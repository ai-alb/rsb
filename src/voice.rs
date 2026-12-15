//! Over 500 lines on purpose: the reading thread and its control stay together.
//! Read aloud: the text from the top of the screen through Paradee, all files from the voice folder. The bar buttons and the
//! dialog that steer it are `bar.rs` and `readbox.rs`.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::ops::{Range, RangeInclusive};
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui;
use ort::environment::Environment;
use ort::session::Session;

use crate::chunks::{self, Chunk, Maker, Sentence};
use crate::db::Db;
use crate::g2p::{self, Json};
use crate::names::Names;
use crate::onnxpatch;
use crate::phonemize::Phonemizer;
use crate::scroll::Glide;
use crate::sound::{play, silence, wav, Playing};

/// Read aloud keeps the sentence this far down the view, as a share of its height (html `ttsScrollTo`: a quarter).
const READ_LINE: f32 = 0.25;
/// Samples per second of the model's audio.
pub const RATE: usize = 24_000;
/// A voice of the model: its position in the voice list of `config.json` and its name in the dialog.
pub struct Choice {
    pub id: i64,
    pub name: &'static str,
}

/// `bf_isabella` only (user 2026-12-13: `af_heart` dropped).
pub const VOICES: [Choice; 1] = [Choice { id: 1, name: "Isabella (UK English, female)" }];
/// What the dialog lets the user set (html `#rsp`, `#rvl`).
pub const SPEED: RangeInclusive<f32> = 0.5..=2.0;
pub const VOLUME: RangeInclusive<f32> = 0.0..=100.0;
/// Speed (the model's `speed` input) is read when a call is asked for (one ahead), volume when its sound starts. Defaults: speed 1.0,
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

/// How the word being read is marked (html `#hls`, CSS 1845, JS 2494): soft block 40 %, underline, strong block 75 %, off.
pub const HIGHLIGHTS: [&str; 4] = ["Soft block (current)", "Underline", "Strong block", "Off"];
static HIGHLIGHT_NOW: AtomicUsize = AtomicUsize::new(0);

pub fn highlight() -> usize {
    HIGHLIGHT_NOW.load(Ordering::Relaxed)
}

pub fn set_highlight(value: usize) {
    HIGHLIGHT_NOW.store(value.min(HIGHLIGHTS.len() - 1), Ordering::Relaxed);
}

pub fn set_volume(value: f32) {
    VOLUME_NOW.store(value.clamp(*VOLUME.start(), *VOLUME.end()).to_bits(), Ordering::Relaxed);
}
/// The files the voice needs in its folder.
pub const FILES: [&str; 8] = ["onnxruntime.dll", "paradee.onnx", "config.json", "gb_gold.json", "gb_silver.json", "g2p.onnx", "g2p.json", "en-tags.json"];
/// ONNX Runtime allows one environment per process: it is made once and kept.
static ENV: OnceLock<Environment> = OnceLock::new();

/// What the controls tell the reading thread, and the sentence it is reading.
#[derive(Default)]
struct Control {
    stop: AtomicBool,
    paused: AtomicBool,
    /// Sentences to move by; 0: none.
    skip: AtomicIsize,
    /// A clicked place to go on from: its block and byte in the block text.
    seek: Mutex<Option<(usize, usize)>>,
    /// The sentence being read: its block, its bytes in the block text, and whether the view may jump to it (the first
    /// one, or the one after Previous / Next).
    block: AtomicUsize,
    from: AtomicUsize,
    to: AtomicUsize,
    first: AtomicBool,
    /// Sentences announced so far.
    count: AtomicUsize,
    /// The word being said (its block and bytes in the block text), when there is one.
    word_on: AtomicBool,
    word_block: AtomicUsize,
    word_from: AtomicUsize,
    word_to: AtomicUsize,
    /// The sound being played has no word times: its sentence is marked instead.
    wordless: AtomicBool,
    /// The reading came to the end of the book and paused there: Play does nothing then (user 2026-12-15). Previous or a click go on.
    ended: AtomicBool,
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

    pub fn paused(&self) -> bool {
        self.control.paused.load(Ordering::Relaxed)
    }

    /// The reading came to the end of its text and waits there.
    pub fn ended(&self) -> bool {
        self.control.ended.load(Ordering::Relaxed)
    }

    /// The previous (-1) or the next (1) sentence.
    pub fn skip(&self, by: isize) {
        self.control.skip.store(by, Ordering::Relaxed);
    }

    /// Goes on from the word at byte `byte` of block `block`, also when paused.
    pub fn seek(&self, block: usize, byte: usize) {
        if let Ok(mut seek) = self.control.seek.lock() {
            *seek = Some((block, byte));
        }
        self.control.paused.store(false, Ordering::Relaxed);
    }

    pub fn toggle_pause(&self) {
        if self.control.ended.load(Ordering::Relaxed) {
            return;
        }
        self.control.paused.fetch_xor(true, Ordering::Relaxed);
    }

    pub fn stop(&mut self) {
        self.control.stop.store(true, Ordering::Relaxed);
        self.job = None;
    }

    /// The view is about to jump elsewhere (html `ttsYield`): reading pauses, or following it would pull the view back. The engine
    /// stays on (user 2026-12-14): only the stop button or key, another book or an error ends it.
    pub fn give_way(&self) {
        if self.busy() {
            self.control.paused.store(true, Ordering::Relaxed);
        }
    }

    /// Reads `blocks` (block number, text) on its own thread, from block `top`, or from the word at byte `byte` of it.
    pub fn start(&mut self, ctx: &egui::Context, blocks: Vec<(usize, String)>, top: usize, byte: Option<usize>) {
        self.stop();
        self.seen = 0;
        self.control = Arc::new(Control::default());
        // A click starts as a jump within the reading.
        if let Some(byte) = byte {
            self.seek(top, byte);
        }
        let (send, receive) = mpsc::channel();
        let (ctx, folder, control, voice) = (ctx.clone(), self.folder(), self.control.clone(), self.choice().id);
        std::thread::spawn(move || {
            let _ = send.send(read_aloud(&folder, voice, &blocks, top, &control, &ctx));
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

    /// The word being said, as (block, bytes in the block text), while the voice reads.
    pub fn word(&self) -> Option<(usize, Range<usize>)> {
        let c = &self.control;
        (self.busy() && c.word_on.load(Ordering::Relaxed)).then(|| (c.word_block.load(Ordering::Relaxed), c.word_from.load(Ordering::Relaxed)..c.word_to.load(Ordering::Relaxed)))
    }

    /// The voice reads and the model gave no word times for what is heard.
    pub fn wordless(&self) -> bool {
        self.busy() && self.control.wordless.load(Ordering::Relaxed)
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

fn read_aloud(folder: &Path, voice: i64, blocks: &[(usize, String)], top: usize, control: &Control, ctx: &egui::Context) -> Result<(), String> {
    let files = FILES.map(|name| folder.join(name));
    for file in &files {
        if !file.is_file() {
            return Err(format!("file not found: {}", file.display()));
        }
    }
    let [dll, model, config, gold, silver, names_model, names_json, tags] = files;
    let read = |file: &Path| std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()));
    let phonemizer = Phonemizer::load(&read(&gold)?, &read(&silver)?, &read(&tags)?)?;
    let Json::Obj(mut config) = g2p::parse(&mut read(&config)?.chars().peekable(), 0) else { return Err("config.json is not readable".to_owned()) };
    let Some(Json::Obj(vocab)) = config.remove("vocab") else { return Err("config.json has no vocab".to_owned()) };
    let env = environment(&dll)?;
    let mut builder = Session::builder(env).map_err(|e| e.to_string())?;
    // The model with its token lengths as an output (`onnxpatch`); the plain file when that fails.
    let patched = std::fs::read(&model).ok().and_then(|bytes| onnxpatch::with_output(&bytes, chunks::DURATIONS).ok());
    let session = match patched.map(|bytes| builder.commit_from_memory(&bytes)) {
        Some(Ok(session)) => session,
        _ => builder.commit_from_file(&model).map_err(|e| e.to_string())?,
    };
    let names = Names::load(env, &names_model, &read(&names_json)?)?;
    let mut maker = Maker { session, names, phonemizer, vocab, voice };
    // Each sentence with its place in the block text, in bytes.
    let list: Vec<Sentence> = blocks
        .iter()
        .flat_map(|(block, whole)| {
            let base = whole.as_ptr() as usize;
            chunks::sentences(whole).into_iter().map(move |s| {
                let from = s.as_ptr() as usize - base;
                Sentence { block: *block, whole: whole.as_str(), from, to: from + s.len() }
            })
        })
        .collect();
    let list = list.as_slice();
    std::thread::scope(|scope| {
        let (ask, asked) = mpsc::channel::<Ask>();
        let (give, made) = mpsc::channel();
        // Ends when `ask` is dropped, at the end of `perform`.
        scope.spawn(move || {
            for (from, speed, word) in asked {
                let made = match word {
                    Some(byte) => maker.jump(list, from, byte, speed),
                    None => maker.make(list, from, speed),
                };
                if give.send(made).is_err() {
                    break;
                }
            }
        });
        let start = list.partition_point(|s| s.block < top);
        perform(ask, made, list, start, control, ctx)
    })
}

/// A call to make: its first sentence, the speed, and the clicked byte when it starts at a clicked word.
type Ask = (usize, f32, Option<usize>);

/// Plays the calls one after the other and does what the controls say. Each next call is asked for while one plays.
fn perform(
    ask: Sender<Ask>,
    made: Receiver<Result<Chunk, String>>,
    list: &[Sentence],
    start: usize,
    control: &Control,
    ctx: &egui::Context,
) -> Result<(), String> {
    let gone = || "the voice engine stopped".to_owned();
    // The sentence to read from, and the one that is heard.
    let (mut at, mut now): (usize, usize) = (start, start);
    // The clicked byte the call at `at` starts from, until that call is taken.
    let mut word: Option<usize> = None;
    // The call that starts at `at`, the one made ahead, and the start of the one that is being made.
    let (mut chunk, mut next): (Option<Chunk>, Option<Chunk>) = (None, None);
    let mut asked: Option<(usize, Option<usize>)> = None;
    let mut began: Option<Instant> = None;
    let mut told: Option<usize> = None;
    // The view may jump to the sentence: the first one, or the one after Previous / Next.
    let mut jump = true;
    let mut sound;
    let mut tell = |heard: usize, jump: &mut bool| {
        let Some(s) = list.get(heard) else { return };
        if told == Some(heard) && !*jump {
            return;
        }
        told = Some(heard);
        control.block.store(s.block, Ordering::Relaxed);
        control.from.store(s.from, Ordering::Relaxed);
        control.to.store(s.to, Ordering::Relaxed);
        control.first.store(*jump, Ordering::Relaxed);
        control.count.fetch_add(1, Ordering::Release);
        ctx.request_repaint();
        *jump = false;
    };
    // The word to mark: told to the view when it changes.
    let light = |word: Option<&chunks::Timed>| match word {
        Some(w) => {
            let same = control.word_on.load(Ordering::Relaxed) && control.word_block.load(Ordering::Relaxed) == w.block && control.word_from.load(Ordering::Relaxed) == w.from;
            control.word_block.store(w.block, Ordering::Relaxed);
            control.word_from.store(w.from, Ordering::Relaxed);
            control.word_to.store(w.to, Ordering::Relaxed);
            control.word_on.store(true, Ordering::Relaxed);
            control.wordless.store(false, Ordering::Relaxed);
            if !same {
                ctx.request_repaint();
            }
        }
        None => {
            let had = control.word_on.swap(false, Ordering::Relaxed);
            if !control.wordless.swap(true, Ordering::Relaxed) || had {
                ctx.request_repaint();
            }
        }
    };
    while !control.stop.load(Ordering::Relaxed) {
        let clicked = control.seek.lock().ok().and_then(|mut s| s.take());
        if let Some((block, byte)) = clicked {
            control.ended.store(false, Ordering::Relaxed);
            silence();
            // Nothing is marked until the sound from the clicked word starts (html `ttsClick`).
            control.word_on.store(false, Ordering::Relaxed);
            control.wordless.store(false, Ordering::Relaxed);
            ctx.request_repaint();
            // The sentence of the byte, or the first one after it.
            at = list.partition_point(|s| (s.block, s.to) <= (block, byte)).min(list.len().saturating_sub(1));
            now = at;
            word = list.get(at).map(|s| if s.block == block { byte } else { 0 });
            (chunk, next, began, jump) = (None, None, None, true);
        }
        if at >= list.len() {
            if list.is_empty() {
                break;
            }
            // The end of the reading: the engine stays on, paused at the last sentence (user 2026-12-14). Play, Previous or a click
            // on a word goes on from there.
            control.paused.store(true, Ordering::Relaxed);
            control.ended.store(true, Ordering::Relaxed);
            ctx.request_repaint();
            let last = list.len() - 1;
            (at, now) = (last, last);
            (chunk, next, asked, began) = (None, None, None, None);
        }
        loop {
            match made.try_recv() {
                Ok(Ok(done)) => {
                    if asked == Some((done.from, done.word)) {
                        asked = None;
                    }
                    next = Some(done);
                }
                Ok(Err(e)) => return Err(e),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Err(gone()),
            }
        }
        if chunk.is_none() && next.as_ref().is_some_and(|c| c.from == at && c.speed == speed() && c.word == word) {
            chunk = next.take();
            word = None;
        }
        let by = control.skip.swap(0, Ordering::Relaxed);
        if by != 0 {
            control.ended.store(false, Ordering::Relaxed);
            silence();
            at = now.saturating_add_signed(by);
            now = at;
            (chunk, began, jump, word) = (None, None, true, None);
            continue;
        }
        let paused = control.paused.load(Ordering::Relaxed);
        // Where the next call starts, once this one is over; `drop_call`: this one no longer starts at `at`.
        let (mut done, mut drop_call) = (None, false);
        match (&chunk, began) {
            (Some(c), Some(t)) => {
                if paused {
                    // Play again starts the sentence that was heard from its beginning.
                    silence();
                    began = None;
                    if now != at {
                        at = now;
                        drop_call = true;
                    }
                } else if t.elapsed() >= c.length() + c.pause {
                    done = Some(c.end);
                } else {
                    let heard = t.elapsed().as_secs_f32();
                    now = c.heard(heard);
                    tell(now, &mut jump);
                    light(c.word_at(heard));
                }
            }
            (Some(c), None) => {
                if c.samples.is_empty() {
                    done = Some(c.end);
                } else {
                    now = at;
                    tell(now, &mut jump);
                    if !paused {
                        light(c.word_at(0.0));
                        sound = Playing(wav(&c.samples, volume() / 100.0));
                        play(&sound.0)?;
                        began = Some(Instant::now());
                    }
                }
            }
            (None, _) => {
                // Not at the end of the book: the last sentence would be made again and never played (R55).
                if asked != Some((at, word)) && !control.ended.load(Ordering::Relaxed) {
                    ask.send((at, speed(), word)).map_err(|_| gone())?;
                    asked = Some((at, word));
                }
            }
        }
        if drop_call {
            chunk = None;
        }
        if let Some(end) = done {
            silence();
            at = end;
            now = end;
            (chunk, began) = (None, None);
            continue;
        }
        if let Some(c) = &chunk {
            if c.end < list.len() && asked != Some((c.end, None)) && next.as_ref().is_none_or(|n| n.from != c.end || n.speed != speed() || n.word.is_some()) {
                ask.send((c.end, speed(), None)).map_err(|_| gone())?;
                asked = Some((c.end, None));
            }
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    Ok(())
}

/// The runtime of the first folder used stays loaded until the app closes.
pub(crate) fn environment(dll: &Path) -> Result<&'static Environment, String> {
    // The reading thread and the word scan (`pronscan.rs`) may both ask first: one loads, the other waits.
    static LOADING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = LOADING.lock();
    if let Some(env) = ENV.get() {
        return Ok(env);
    }
    // Loaded by full path, so that an older copy in the Windows folder is never picked up.
    let env = ort::init_from(dll).map_err(|e| e.to_string())?.build().map_err(|e| e.to_string())?;
    Ok(ENV.get_or_init(|| env))
}
