//! Turning what the person picked into attachments, off the main thread: photos decoded with
//! their orientation, edited (rotated, cropped, drawn on), resized to 1600 pixels on the longest
//! side (3000 in HD) and saved as JPEG at about 80%, with a thumbnail of 8 KB at most. Other
//! files go as they are.

use std::io::Cursor;

use buccanet_sdk::{AttachmentDraft, AttachmentKind};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageReader, Rgba, RgbaImage};

/// The longest side of a photo sent, and in HD.
pub const IMAGE_SIDE: u32 = 1600;
pub const IMAGE_SIDE_HD: u32 = 3000;
const JPEG_QUALITY: u8 = 80;
/// What the SDK accepts for one attachment, as the core says, and for one thumbnail.
pub const ATTACHMENT_MAX: usize = buccanet_sdk::ATTACHMENT_MAX_BYTES as usize;
const THUMBNAIL_MAX: usize = 8 * 1024;
const THUMBNAIL_SIDE: u32 = 96;
/// A room's photo: its side and its size at most.
const ROOM_PHOTO_SIDE: u32 = 512;
const ROOM_PHOTO_MAX: usize = 64 * 1024;

/// A line drawn on a photo: its colour, its width as a share of the photo's shorter side, and
/// its points as shares of the photo's width and height.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    pub color: [u8; 4],
    pub width: f32,
    pub points: Vec<(f32, f32)>,
}

/// Decodes a photo upright, at most the HD size, as the editor's working copy.
pub fn load_image(bytes: &[u8]) -> Result<DynamicImage, String> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|error| error.to_string())?;
    let mut decoder = reader.into_decoder().map_err(|error| error.to_string())?;
    let orientation = decoder.orientation().ok();
    let mut image = DynamicImage::from_decoder(decoder).map_err(|error| error.to_string())?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    Ok(fit(image, IMAGE_SIDE_HD))
}

/// The image scaled down so its longest side is at most `side`.
fn fit(image: DynamicImage, side: u32) -> DynamicImage {
    if image.width().max(image.height()) <= side {
        return image;
    }
    image.resize(side, side, FilterType::Lanczos3)
}

fn jpeg(image: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let rgb = image.to_rgb8();
    JpegEncoder::new_with_quality(&mut bytes, quality).encode_image(&rgb).map_err(|error| error.to_string())?;
    Ok(bytes)
}

/// A JPEG thumbnail of 8 KB at most: smaller and plainer until it fits.
pub fn thumbnail(image: &DynamicImage) -> Result<Vec<u8>, String> {
    let mut side = THUMBNAIL_SIDE;
    loop {
        let small = image.thumbnail(side, side);
        for quality in [60, 45, 30] {
            let bytes = jpeg(&small, quality)?;
            if bytes.len() <= THUMBNAIL_MAX {
                return Ok(bytes);
            }
        }
        side = side * 3 / 4;
        if side < 8 {
            return Err("no thumbnail fits in 8 KB".into());
        }
    }
}

/// The photo as sent: resized, compressed, with its thumbnail and size.
pub fn image_draft(image: &DynamicImage, hd: bool, name: Option<String>) -> Result<AttachmentDraft, String> {
    let sent = fit(image.clone(), if hd { IMAGE_SIDE_HD } else { IMAGE_SIDE });
    let bytes = jpeg(&sent, JPEG_QUALITY)?;
    Ok(AttachmentDraft {
        kind: Some(AttachmentKind::Image),
        mime: "image/jpeg".into(),
        name,
        width: Some(sent.width()),
        height: Some(sent.height()),
        thumbnail: thumbnail(&sent)?,
        bytes,
        ..AttachmentDraft::default()
    })
}

/// An animated picture as it is, with a thumbnail of its first frame.
pub fn gif_draft(bytes: Vec<u8>, name: Option<String>) -> Result<AttachmentDraft, String> {
    if bytes.len() > ATTACHMENT_MAX {
        return Err("this picture is larger than 16 MB".into());
    }
    let first = load_image(&bytes)?;
    Ok(AttachmentDraft {
        kind: Some(AttachmentKind::Image),
        mime: "image/gif".into(),
        name,
        width: Some(first.width()),
        height: Some(first.height()),
        thumbnail: thumbnail(&first)?,
        bytes,
        ..AttachmentDraft::default()
    })
}

/// A document as picked: its bytes, name and type.
pub fn file_draft(bytes: Vec<u8>, name: String, mime: String) -> Result<AttachmentDraft, String> {
    if bytes.len() > ATTACHMENT_MAX {
        return Err(format!("{name} is larger than 16 MB"));
    }
    Ok(AttachmentDraft { kind: Some(AttachmentKind::File), mime, name: Some(name), bytes, ..AttachmentDraft::default() })
}

/// A room's photo: the middle square, at most 512 pixels, as JPEG of 64 KB at most.
pub fn square_photo(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let image = load_image(bytes)?;
    let side = image.width().min(image.height());
    let square = image.crop_imm((image.width() - side) / 2, (image.height() - side) / 2, side, side);
    let mut size = ROOM_PHOTO_SIDE.min(side);
    loop {
        let small = square.resize(size, size, FilterType::Lanczos3);
        for quality in [85, 70, 55] {
            let encoded = jpeg(&small, quality)?;
            if encoded.len() <= ROOM_PHOTO_MAX {
                return Ok(encoded);
            }
        }
        size = size * 3 / 4;
        if size < 32 {
            return Err("this picture does not fit in 64 KB".into());
        }
    }
}

/// Turns the image a quarter to the right.
pub fn rotate(image: &DynamicImage) -> DynamicImage {
    image.rotate90()
}

/// Keeps the part of the image inside `(x, y, width, height)`, given as shares of its size.
pub fn crop(image: &DynamicImage, area: (f32, f32, f32, f32)) -> DynamicImage {
    let (w, h) = (image.width() as f32, image.height() as f32);
    let (x, y) = ((area.0 * w).round() as u32, (area.1 * h).round() as u32);
    let width = ((area.2 * w).round() as u32).clamp(1, image.width() - x.min(image.width() - 1));
    let height = ((area.3 * h).round() as u32).clamp(1, image.height() - y.min(image.height() - 1));
    image.crop_imm(x, y, width, height)
}

/// Paints the strokes into the image's pixels, as round dabs along each segment.
pub fn draw(image: &DynamicImage, strokes: &[Stroke]) -> DynamicImage {
    let mut pixels: RgbaImage = image.to_rgba8();
    let (w, h) = (pixels.width() as f32, pixels.height() as f32);
    for stroke in strokes {
        let radius = (stroke.width * w.min(h) / 2.0).max(1.0);
        let points: Vec<(f32, f32)> = stroke.points.iter().map(|(x, y)| (x * w, y * h)).collect();
        let segments = points.windows(2).map(|pair| (pair[0], pair[1])).chain(points.first().map(|point| (*point, *point)));
        for (from, to) in segments {
            let steps = ((to.0 - from.0).hypot(to.1 - from.1) / (radius / 2.0)).ceil().max(1.0) as usize;
            for step in 0..=steps {
                let t = step as f32 / steps as f32;
                dab(&mut pixels, (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t), radius, stroke.color);
            }
        }
    }
    DynamicImage::ImageRgba8(pixels)
}

fn dab(pixels: &mut RgbaImage, center: (f32, f32), radius: f32, color: [u8; 4]) {
    let (left, right) = ((center.0 - radius).max(0.0) as u32, ((center.0 + radius) as u32).min(pixels.width().saturating_sub(1)));
    let (top, bottom) = ((center.1 - radius).max(0.0) as u32, ((center.1 + radius) as u32).min(pixels.height().saturating_sub(1)));
    for y in top..=bottom {
        for x in left..=right {
            if (x as f32 - center.0).hypot(y as f32 - center.1) <= radius {
                pixels.put_pixel(x, y, Rgba(color));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use image::GenericImageView;

    use super::*;

    /// A noisy photo, the worst case for JPEG size.
    fn noisy(width: u32, height: u32) -> DynamicImage {
        let mut seed = 7u32;
        DynamicImage::ImageRgba8(RgbaImage::from_fn(width, height, |_, _| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            let [a, b, c, _] = seed.to_le_bytes();
            Rgba([a, b, c, 255])
        }))
    }

    #[test]
    fn a_photo_is_resized_to_its_longest_side_with_a_small_thumbnail() {
        let draft = image_draft(&noisy(2400, 1200), false, None).expect("a draft");
        assert_eq!((draft.width, draft.height), (Some(1600), Some(800)));
        assert!(draft.thumbnail.len() <= THUMBNAIL_MAX, "{}", draft.thumbnail.len());
        assert_eq!(&draft.bytes[..2], &[0xFF, 0xD8]);
    }

    #[test]
    fn hd_keeps_more_pixels_and_small_photos_keep_theirs() {
        let draft = image_draft(&noisy(3200, 1600), true, None).expect("a draft");
        assert_eq!(draft.width, Some(3000));
        assert_eq!(image_draft(&noisy(300, 200), false, None).expect("a draft").width, Some(300));
    }

    #[test]
    fn a_room_photo_is_a_square_under_64_kb() {
        let image = noisy(1200, 800);
        let mut png = Vec::new();
        image.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).expect("a png");
        let photo = square_photo(&png).expect("a photo");
        let decoded = load_image(&photo).expect("a jpeg");
        assert!(photo.len() <= ROOM_PHOTO_MAX && decoded.width() == decoded.height(), "{} bytes", photo.len());
    }

    #[test]
    fn rotating_crops_and_drawing_change_the_pixels() {
        let image = DynamicImage::ImageRgba8(RgbaImage::from_pixel(40, 20, Rgba([255, 255, 255, 255])));
        assert_eq!((rotate(&image).width(), rotate(&image).height()), (20, 40));
        assert_eq!(crop(&image, (0.5, 0.0, 0.5, 0.5)).dimensions(), (20, 10));
        let stroke = Stroke { color: [255, 0, 0, 255], width: 0.2, points: vec![(0.1, 0.5), (0.9, 0.5)] };
        let drawn = draw(&image, &[stroke]).to_rgba8();
        assert_eq!(drawn.get_pixel(20, 10), &Rgba([255, 0, 0, 255]));
        assert_eq!(drawn.get_pixel(20, 0), &Rgba([255, 255, 255, 255]));
    }
}
