//! Define (`D`, html line 2854): the selected text is searched on Google as `define <text>`.
//! egui does not hand out the selected text. It puts it in a copy command only when it sees a copy event. So `D` sends
//! one copy event, and this plugin takes the text out of the output before it reaches the clipboard: the user's
//! clipboard stays as it was. The text arrives one frame later (`answer`).

use eframe::egui;

#[derive(Default)]
struct Capture {
    /// The next output holds the answer.
    armed: bool,
    text: Option<String>,
}

impl egui::Plugin for Capture {
    fn debug_name(&self) -> &'static str {
        "define"
    }

    fn output_hook(&mut self, _ctx: &egui::Context, output: &mut egui::FullOutput) {
        if !self.armed {
            return;
        }
        self.armed = false;
        let commands = &mut output.platform_output.commands;
        if let Some(at) = commands.iter().position(|c| matches!(c, egui::OutputCommand::CopyText(_))) {
            if let egui::OutputCommand::CopyText(text) = commands.remove(at) {
                self.text = Some(text);
            }
        }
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

/// The selected text asked for, once. None: nothing was asked, or nothing was selected.
pub fn answer(ctx: &egui::Context) -> Option<String> {
    ctx.plugin::<Capture>().lock().text.take()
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
