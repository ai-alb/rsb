//! JPEG and PNG (design N6). JPEG goes through `jpeg-decoder`, as in `rsp`.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::sync::mpsc;

use eframe::egui;

const MAX_SIDE: u32 = 16_384;
const MAX_PIXELS: u64 = 40_000_000;
/// Longest side of a texture; bigger pictures are shrunk.
const TEXTURE_SIDE: u32 = 2048;

pub struct Picture {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

fn is_jpeg(data: &[u8]) -> bool {
    data.starts_with(&[0xFF, 0xD8])
}

/// Reads only the header. None for other formats and for oversized pictures.
pub fn probe(data: Vec<u8>) -> Option<Picture> {
    let (width, height) = if is_jpeg(&data) {
        let mut d = jpeg_decoder::Decoder::new(Cursor::new(&data));
        d.read_info().ok()?;
        let i = d.info()?;
        (i.width as u32, i.height as u32)
    } else if data.starts_with(b"\x89PNG") {
        image::ImageReader::with_format(Cursor::new(&data), image::ImageFormat::Png).into_dimensions().ok()?
    } else {
        return None;
    };
    let ok = width > 0 && height > 0 && width <= MAX_SIDE && height <= MAX_SIDE && width as u64 * height as u64 <= MAX_PIXELS;
    ok.then_some(Picture { data, width, height })
}

/// Stored cover size (library), and the size it is shrunk to for the recents popup.
const COVER: (u32, u32) = (240, 360);
const SMALL_COVER: (u32, u32) = (96, 144);

/// A PNG of a cover, fitted into `COVER`.
pub fn thumbnail(data: &[u8]) -> Option<Vec<u8>> {
    let img = load(data)?.thumbnail(COVER.0, COVER.1).into_rgb8();
    let mut png = Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(png.into_inner())
}

/// A stored cover from before the library (fitted into 96 x 144): to be made again.
pub fn outdated(png: &[u8]) -> bool {
    probe(png.to_vec()).is_some_and(|p| p.width < COVER.0 && p.height < COVER.1)
}

/// A stored cover shrunk for the popup: drawing the large one that small would shimmer.
pub fn small(data: &[u8]) -> Option<egui::ColorImage> {
    let rgba = load(data)?.thumbnail(SMALL_COVER.0, SMALL_COVER.1).into_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

fn load(data: &[u8]) -> Option<image::DynamicImage> {
    if is_jpeg(data) {
        jpeg(data)
    } else {
        image::load_from_memory_with_format(data, image::ImageFormat::Png).ok()
    }
}

pub fn decode(data: &[u8]) -> Option<egui::ColorImage> {
    let mut img = load(data)?;
    if img.width() > TEXTURE_SIDE || img.height() > TEXTURE_SIDE {
        img = img.thumbnail(TEXTURE_SIDE, TEXTURE_SIDE);
    }
    let rgba = img.into_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

fn jpeg(data: &[u8]) -> Option<image::DynamicImage> {
    use image::DynamicImage;
    use jpeg_decoder::PixelFormat;
    let mut d = jpeg_decoder::Decoder::new(Cursor::new(data));
    let px = d.decode().ok()?;
    let i = d.info()?;
    let (w, h) = (i.width as u32, i.height as u32);
    match i.pixel_format {
        PixelFormat::RGB24 => image::RgbImage::from_raw(w, h, px).map(DynamicImage::ImageRgb8),
        PixelFormat::L8 => image::GrayImage::from_raw(w, h, px).map(DynamicImage::ImageLuma8),
        // Adobe CMYK as the decoder returns it: inverted, so ink times black.
        PixelFormat::CMYK32 => {
            let rgb = px.chunks_exact(4).flat_map(|p| [0, 1, 2].map(|c| (p[c] as u16 * p[3] as u16 / 255) as u8)).collect();
            image::RgbImage::from_raw(w, h, rgb).map(DynamicImage::ImageRgb8)
        }
        PixelFormat::L16 => None,
    }
}

/// At most this many pictures are decoded at the same time.
const MAX_JOBS: usize = 2;

/// Textures of the book pictures, by picture number. A picture is decoded on a thread: the window does not wait for a large one.
#[derive(Default)]
pub struct Textures {
    /// Decoded pictures; `None` = could not be decoded.
    done: HashMap<usize, Option<egui::TextureHandle>>,
    /// Pictures being decoded.
    wait: HashMap<usize, mpsc::Receiver<Option<egui::ColorImage>>>,
}

/// What `Textures::get` has for a picture.
pub enum Shown<'a> {
    Ready(&'a egui::TextureHandle),
    Waiting,
    Failed,
}

impl Textures {
    /// Takes every picture whose thread has finished, also those no longer near the screen: a finished job must not hold one of
    /// the `MAX_JOBS` places for ever (R57).
    fn collect(&mut self, ctx: &egui::Context) {
        let mut finished = Vec::new();
        for (n, rx) in &self.wait {
            match rx.try_recv() {
                Ok(image) => finished.push((*n, image)),
                Err(mpsc::TryRecvError::Empty) => {}
                Err(mpsc::TryRecvError::Disconnected) => finished.push((*n, None)),
            }
        }
        for (n, image) in finished {
            self.wait.remove(&n);
            let handle = image.map(|image| ctx.load_texture(format!("picture{n}"), image, egui::TextureOptions::LINEAR));
            self.done.insert(n, handle);
        }
    }

    /// The texture of picture `n`. Starts the decode of `data` when it has not been asked for; the thread repaints when done.
    pub fn get(&mut self, ctx: &egui::Context, n: usize, data: &[u8]) -> Shown<'_> {
        self.collect(ctx);
        if self.wait.contains_key(&n) {
            return Shown::Waiting;
        }
        if !self.done.contains_key(&n) {
            // The next frame asks again; a finished thread repaints.
            if self.wait.len() >= MAX_JOBS {
                return Shown::Waiting;
            }
            let (tx, rx) = mpsc::channel();
            let (data, ctx) = (data.to_vec(), ctx.clone());
            let job = move || {
                let _ = tx.send(decode(&data));
                ctx.request_repaint();
            };
            if std::thread::Builder::new().name("picture".into()).spawn(job).is_err() {
                self.done.insert(n, None);
                return Shown::Failed;
            }
            self.wait.insert(n, rx);
            return Shown::Waiting;
        }
        match self.done.get(&n) {
            Some(Some(t)) => Shown::Ready(t),
            _ => Shown::Failed,
        }
    }

    /// How many pictures hold a texture.
    pub fn count(&self) -> usize {
        self.done.len()
    }

    /// Drops every picture not in `used`; a decode not wanted any more is not collected.
    pub fn keep(&mut self, used: &HashSet<usize>) {
        self.done.retain(|n, _| used.contains(n));
        self.wait.retain(|n, _| used.contains(n));
    }

    pub fn clear(&mut self) {
        self.done.clear();
        self.wait.clear();
    }
}
