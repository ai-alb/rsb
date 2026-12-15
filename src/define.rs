//! Define (`D`, html line 2854): the selected text is searched on Google as `define <text>`.
//! egui does not hand out the selected text. It puts it in a copy command only when it sees a copy event. So `D` sends
//! one copy event, and this plugin takes the text out of the output before it reaches the clipboard: the user's
//! clipboard stays as it was. The text arrives one frame later (`answer`). A right press is handled the same way (`menu`).
//! A copy by the user (Ctrl+C) is taken out the same way and put back one frame later without the note marks (`copied`).

use eframe::egui;

#[derive(Default)]
struct Capture {
    /// The next output holds the answer.
    armed: bool,
    text: Option<String>,
    /// Where a right press was taken out of the input: the answer is for the right-click menu (`copymenu.rs`), not for `D`.
    at: Option<egui::Pos2>,
    /// The input of this frame has a copy that the user made (Ctrl+C).
    user: bool,
    /// The text of that copy, taken out of the output: the app cleans it and copies it again (`copied`).
    copied: Option<String>,
}

/// Takes the copy command out of `commands`: its text.
fn take_copy(commands: &mut Vec<egui::OutputCommand>) -> Option<String> {
    let at = commands.iter().position(|c| matches!(c, egui::OutputCommand::CopyText(_)))?;
    match commands.remove(at) {
        egui::OutputCommand::CopyText(text) => Some(text),
        _ => None,
    }
}

impl egui::Plugin for Capture {
    fn debug_name(&self) -> &'static str {
        "define"
    }

    /// A right press is taken out of the input, with its release: egui would end the selection on it (any button). In its place goes
    /// one copy event, so that the selected text is in the output of this frame.
    fn input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        // Before the copy of a right press is added: this one is the user's.
        self.user = input.events.iter().any(|e| matches!(e, egui::Event::Copy));
        let mut pressed = None;
        input.events.retain(|e| match e {
            egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed: down, .. } => {
                if *down {
                    pressed = Some(*pos);
                }
                false
            }
            _ => true,
        });
        if let Some(pos) = pressed {
            self.armed = true;
            self.at = Some(pos);
            input.events.push(egui::Event::Copy);
        }
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        let user = std::mem::take(&mut self.user);
        if !self.armed {
            // Ctrl+C: not in a text box (its text is its own). The text goes back to the clipboard one frame later, cleaned.
            if user && !ctx.text_edit_focused() {
                if let Some(text) = take_copy(&mut output.platform_output.commands) {
                    self.copied = Some(text);
                    ctx.request_repaint();
                }
            }
            return;
        }
        self.armed = false;
        self.text = Some(take_copy(&mut output.platform_output.commands).unwrap_or_default());
    }
}

/// Once, at start.
pub fn setup(ctx: &egui::Context) {
    ctx.add_plugin(Capture::default());
}

/// Asks for the selected text; call `answer` in the frames after.
pub fn ask(ctx: &egui::Context) {
    ctx.plugin::<Capture>().lock().armed = true;
    ctx.input_mut(|i| i.events.push(egui::Event::Copy));
    ctx.request_repaint();
}

/// The text of a Ctrl+C, once. Its copy was taken out of the output, so the app has to copy it again (cleaned of the note marks).
pub fn copied(ctx: &egui::Context) -> Option<String> {
    ctx.plugin::<Capture>().lock().copied.take()
}

/// The selected text asked for, once. None: nothing was asked, or nothing was selected (or the right-click menu has it).
pub fn answer(ctx: &egui::Context) -> Option<String> {
    let plugin = ctx.plugin::<Capture>();
    let mut capture = plugin.lock();
    if capture.at.is_some() {
        return None;
    }
    capture.text.take()
}

/// A right press taken out of the input, once: where it was and the selected text (empty: nothing selected). It comes in the frame
/// after the press.
pub fn menu(ctx: &egui::Context) -> Option<(egui::Pos2, String)> {
    let plugin = ctx.plugin::<Capture>();
    let mut capture = plugin.lock();
    if capture.text.is_none() {
        return None;
    }
    let at = capture.at.take()?;
    Some((at, capture.text.take().unwrap_or_default()))
}

/// The search page for `text`: white space collapsed, 200 characters at most, as the html does. None: nothing to look up.
pub fn url(text: &str) -> Option<String> {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let words: String = words.chars().take(200).collect();
    let words = words.trim();
    if words.is_empty() {
        return None;
    }
    let mut url = String::from("https://www.google.com/search?q=");
    for b in format!("define {words}").bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    Some(url)
}

/// Opens `url` in the browser. No shell: the address is one argument.
pub fn open(url: &str) -> std::io::Result<()> {
    std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn().map(|_| ())
}
