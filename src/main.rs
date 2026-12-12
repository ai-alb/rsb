#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

use eframe::egui;

struct App;

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("rsbk");
            ui.label("EPUB reader. Empty window, nothing built yet.");
        });
    }
}

fn main() -> eframe::Result {
    let vb = egui::ViewportBuilder::default()
        .with_title("rsbk")
        .with_inner_size([1000.0, 700.0])
        .with_min_inner_size([360.0, 500.0]);
    let mut wgpu_cfg = eframe::egui_wgpu::WgpuConfiguration::default();
    // DX12 only: the other wgpu backends are not compiled in (Cargo.toml)
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(c) = &mut wgpu_cfg.wgpu_setup {
        c.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
    }
    let opts = eframe::NativeOptions { viewport: vb, wgpu_options: wgpu_cfg, ..Default::default() };
    eframe::run_native("rsbk", opts, Box::new(|_cc| Ok(Box::new(App))))
}
