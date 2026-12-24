//! Makes a picture small enough for a provider.

use std::io::Cursor;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader};
use paseo_core::pictures::{LARGEST, LONGEST, letters};

/// Tried in this order when the picture is too large as PNG.
const QUALITIES: [u8; 4] = [80, 70, 55, 40];
/// Below this many pixels on the short side, a picture says too little.
const SHORTEST: u32 = 320;

/// The bytes and their kind. If even the smallest is too large, it is the answer, and the provider
/// may refuse it.
pub fn shrink(bytes: &[u8]) -> Result<(Vec<u8>, &'static str), ImageError> {
    let mut decoder = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()?
        .into_decoder()?;
    let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder)?;
    // The new file does not say how to hold it, so it is turned now.
    picture.apply_orientation(turned);
    let (mut width, mut height) = within(picture.width(), picture.height());
    let mut smallest: Option<Vec<u8>> = None;
    loop {
        if (picture.width(), picture.height()) != (width, height) {
            picture = picture.resize_exact(width, height, FilterType::Lanczos3);
        }
        let mut png = vec![];
        picture.write_to(&mut Cursor::new(&mut png), ImageFormat::Png)?;
        if letters(png.len()) <= LARGEST {
            return Ok((png, "image/png"));
        }
        let opaque = picture.to_rgb8();
        for quality in QUALITIES {
            let mut jpeg = vec![];
            JpegEncoder::new_with_quality(&mut jpeg, quality).encode_image(&opaque)?;
            if letters(jpeg.len()) <= LARGEST {
                return Ok((jpeg, "image/jpeg"));
            }
            if smallest.as_ref().is_none_or(|one| jpeg.len() < one.len()) {
                smallest = Some(jpeg);
            }
        }
        (width, height) = (width * 3 / 4, height * 3 / 4);
        if width.min(height) < SHORTEST {
            tracing::warn!("a picture is too large for the provider also at its smallest size");
            return Ok((smallest.unwrap_or(png), "image/jpeg"));
        }
    }
}

/// The largest size of the same shape that providers take.
fn within(width: u32, height: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= LONGEST {
        return (width, height);
    }
    let scaled = |side: u32| {
        let side = u64::from(side) * u64::from(LONGEST) * 2 + u64::from(longest);
        u32::try_from(side / (u64::from(longest) * 2)).map_or(LONGEST, |side| side.max(1))
    };
    (scaled(width), scaled(height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(picture: &DynamicImage) -> Vec<u8> {
        let mut bytes = vec![];
        picture
            .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
            .unwrap();
        bytes
    }

    #[test]
    fn a_large_picture_keeps_its_shape() {
        let (small, mime) = shrink(&png(&DynamicImage::new_rgba8(3000, 1000))).unwrap();
        let small = image::load_from_memory(&small).unwrap();
        assert_eq!((small.width(), small.height()), (2000, 667));
        assert_eq!(mime, "image/png");
        assert_eq!(within(9000, 1), (2000, 1));
        assert!(shrink(b"no picture").is_err());
    }

    #[test]
    fn a_picture_full_of_detail_becomes_a_jpeg() {
        // Noise, which PNG cannot make smaller.
        let mut last = 1_u32;
        let noise = image::RgbImage::from_fn(1500, 1500, |_, _| {
            last = last.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [_, r, g, b] = last.to_le_bytes();
            image::Rgb([r, g, b])
        });
        let (small, mime) = shrink(&png(&noise.into())).unwrap();
        assert_eq!(mime, "image/jpeg");
        assert!(letters(small.len()) <= LARGEST);
    }
}
