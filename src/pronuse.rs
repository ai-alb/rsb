//! The line under a row of the pronunciation list (`design.md` D3, X2): how often the book has the word, a click goes to the
//! first place. The counting needs the book, so the app does it on a thread (`readbox.rs` `count_words`); this keeps what is
//! asked for, what has come back and the click. And the play button of a row (P2).

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, TryRecvError};

use eframe::egui::{self, Color32, Stroke, StrokeKind};

use crate::icons::Icons;
use crate::theme::{self, Colors, ZOOM};
use crate::{pron, widgets};

#[derive(Default)]
pub struct Uses {
    /// The book that the counts are of.
    book: Option<String>,
    /// How often the book has each word (by `pron::key`) and the first block with it.
    found: HashMap<String, (usize, usize)>,
    /// Words with no count yet.
    wanted: Vec<String>,
    /// The words being counted, and where the result comes.
    counting: Option<(Vec<String>, Receiver<Vec<(usize, usize)>>)>,
    /// A count was clicked: the block to go to.
    jump: Option<usize>,
}

impl Uses {
    /// The words to count, once.
    pub fn take_wanted(&mut self) -> Vec<String> {
        std::mem::take(&mut self.wanted)
    }

    /// The count of `words` has started.
    pub fn counting(&mut self, words: Vec<String>, job: Receiver<Vec<(usize, usize)>>) {
        self.counting = Some((words, job));
    }

    /// A clicked count, once: the block to go to.
    pub fn take_jump(&mut self) -> Option<usize> {
        self.jump.take()
    }

    /// The count of `word`, when there is one: times and first block.
    pub fn get(&self, word: &str) -> Option<(usize, usize)> {
        self.found.get(&pron::key(word)).copied()
    }

    /// Takes a finished count. Another book: the counts of the old one go.
    pub fn update(&mut self, book: Option<&str>) {
        if self.book.as_deref() != book {
            *self = Uses { book: book.map(str::to_owned), ..Uses::default() };
        }
        let Some((_, job)) = &self.counting else { return };
        let result = match job.try_recv() {
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Vec::new(),
            Ok(result) => result,
        };
        if let Some((words, _)) = self.counting.take() {
            self.found.extend(words.into_iter().zip(result));
        }
    }

    /// After the panel is drawn. `words`: those of the rows, but not the one being typed. `clicked`: a count was clicked.
    pub fn after<'a>(&mut self, book: Option<&str>, words: impl Iterator<Item = &'a str>, clicked: Option<usize>) {
        if clicked.is_some() {
            self.jump = clicked;
        }
        if book.is_none() || self.counting.is_some() {
            return;
        }
        let mut wanted: Vec<String> = words.map(pron::key).filter(|w| !w.is_empty() && !self.found.contains_key(w)).collect();
        wanted.sort();
        wanted.dedup();
        self.wanted = wanted;
    }
}

/// The line itself. True when clicked.
pub fn line(ui: &mut egui::Ui, times: usize, width: f32, colors: &Colors) -> bool {
    let text = match times {
        0 => "not in this book".to_owned(),
        1 => "used once in this book".to_owned(),
        n => format!("used {n} times in this book"),
    };
    let galley = widgets::text(ui, &text, widgets::font(11.0 * ZOOM), width, 1);
    let sense = if times > 0 { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(galley.size(), sense);
    let ink = if times > 0 && response.hovered() { theme::ACCENT } else { colors.fg.gamma_multiply(0.6) };
    ui.painter().galley(rect.min, galley, ink);
    response.clicked()
}

/// The `new` mark under a row that an LLM answer made or changed (P5), in the accent colour.
pub fn badge(ui: &mut egui::Ui) {
    let galley = widgets::text(ui, "new", widgets::bold(11.0 * ZOOM), 60.0 * ZOOM, 1);
    let (rect, _) = ui.allocate_exact_size(galley.size(), egui::Sense::hover());
    ui.painter().galley(rect.min, galley, theme::ACCENT);
}

/// The play button before a row: a box as the close box, accent under the pointer. While its sample plays it shows stop.
/// Dim and dead without a word. True when clicked.
#[allow(clippy::too_many_arguments)]
pub fn play(ui: &egui::Ui, rect: egui::Rect, id: egui::Id, playing: bool, ready: bool, icons: &Icons, colors: &Colors) -> bool {
    let sense = if ready { egui::Sense::click() } else { egui::Sense::hover() };
    let response = ui.interact(rect, id, sense);
    let hot = ready && (playing || response.hovered());
    let (edge, ink) = if hot {
        (theme::ACCENT, theme::ACCENT)
    } else if ready {
        (colors.border, colors.fg)
    } else {
        (colors.border, colors.fg.gamma_multiply(0.35))
    };
    let scale = rect.width() / 28.0;
    ui.painter().rect(rect, 6.0 * scale, Color32::TRANSPARENT, Stroke::new(1.0, edge), StrokeKind::Inside);
    let icon = if playing { &icons.stop } else { &icons.play };
    crate::icons::paint(ui.painter(), icon, rect.center(), 14.0 * scale, ink);
    response.clicked()
}
