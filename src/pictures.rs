//! JPEG and PNG (design N6). JPEG goes through `jpeg-decoder`, as in `rsp`.

use std::io::Cursor;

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
