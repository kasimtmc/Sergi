//! Reading a photo the way it is shown (its EXIF orientation applied) and writing an edit of it as a JPEG with the
//! original's EXIF (camera, time, place), its orientation tag set to 1 since the pixels are turned now, and its colour
//! profile (the pixels are edited as the photo has them, a camera's often in Display P3).

use crate::{EditStack, render};
use image::{DynamicImage, ImageDecoder, ImageEncoder, ImageReader, RgbaImage};
use img_parts::jpeg::Jpeg;
use img_parts::{ImageEXIF, ImageICC};
use std::path::Path;

pub type Error = Box<dyn std::error::Error + Send + Sync>;

/// JPEG quality of a saved edit, unless the user chose another.
pub const QUALITY: u8 = 92;

pub fn load_oriented(path: &Path) -> Result<RgbaImage, Error> {
    let mut decoder = ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    Ok(img.into_rgba8())
}

/// The EXIF of a JPEG, if any.
fn exif_of(path: &Path) -> Option<img_parts::Bytes> {
    let bytes = std::fs::read(path).ok()?;
    Jpeg::from_bytes(bytes.into()).ok()?.exif()
}

/// The colour profile (ICC) a photo's pixels are in, if it has one for RGB (a grey or CMYK photo is RGB once read: its
/// profile doesn't fit an edit of it).
pub fn color_profile(path: &Path) -> Option<Vec<u8>> {
    let mut decoder = ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    decoder.icc_profile().ok()?.filter(|p| p.get(16..20) == Some(b"RGB "))
}

/// The EXIF and the colour profile put in before the picture's own segments, the profile's parts in order: img-parts
/// puts them after the frame header, where some readers don't look.
fn metadata_first(jpeg: &mut Jpeg) {
    jpeg.segments_mut().sort_by_key(|s| match s.marker() {
        m @ 0xE0..=0xEF => (m, if m == 0xE2 { s.contents().get(12).copied().unwrap_or(0) } else { 0 }),
        _ => (0xFF, 0),
    });
}

/// A JPEG with `profile` put in.
pub fn with_color_profile(jpeg: Vec<u8>, profile: Vec<u8>) -> Result<Vec<u8>, Error> {
    let mut jpeg = Jpeg::from_bytes(jpeg.into())?;
    jpeg.set_icc_profile(Some(profile.into()));
    metadata_first(&mut jpeg);
    Ok(jpeg.encoder().bytes().to_vec())
}

/// Raw EXIF (TIFF) bytes read and changed in place.
struct Tiff<'a> {
    bytes: &'a mut [u8],
    le: bool,
}

impl Tiff<'_> {
    fn new(bytes: &mut [u8]) -> Option<Tiff<'_>> {
        let le = match bytes.get(0..2)? {
            b"II" => true,
            b"MM" => false,
            _ => return None,
        };
        Some(Tiff { bytes, le })
    }

    fn u16(&self, at: usize) -> Option<u16> {
        let b = self.bytes.get(at..at + 2)?.try_into().ok()?;
        Some(if self.le { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let b = self.bytes.get(at..at + 4)?.try_into().ok()?;
        Some(if self.le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    }

    /// Where `tag`'s entry is in the directory at `ifd`.
    fn entry(&self, ifd: usize, tag: u16) -> Option<usize> {
        let n = self.u16(ifd)? as usize;
        (0..n).map(|i| ifd + 2 + i * 12).find(|&e| self.u16(e) == Some(tag))
    }

    /// An entry's one number (a SHORT or a LONG).
    fn number(&self, entry: usize) -> Option<u32> {
        if self.u16(entry + 2)? == 3 { self.u16(entry + 8).map(u32::from) } else { self.u32(entry + 8) }
    }

    /// The orientation tag, if there is one, set to upright.
    fn set_upright(&mut self) -> Option<()> {
        let e = self.entry(self.u32(4)? as usize, 0x0112)?;
        // (as a SHORT whatever it was: some cameras write a LONG)
        let short = |v: u16| if self.le { v.to_le_bytes() } else { v.to_be_bytes() };
        let (kind, one) = (short(3), short(1));
        let field = self.bytes.get_mut(e + 2..e + 12)?;
        field[..2].copy_from_slice(&kind);
        field[6..8].copy_from_slice(&one);
        field[8..].fill(0);
        Some(())
    }

    /// The small picture in it (the second directory's) blanked and no longer pointed to.
    fn drop_thumbnail(&mut self) -> Option<()> {
        let first = self.u32(4)? as usize;
        let link = first + 2 + self.u16(first)? as usize * 12;
        let second = self.u32(link)? as usize;
        if second == 0 {
            return None;
        }
        self.bytes.get_mut(link..link + 4)?.fill(0);
        // (a JPEG's place and length, or plain pixels')
        for (at, len) in [(0x0201, 0x0202), (0x0111, 0x0117)] {
            if let (Some(a), Some(l)) = (self.entry(second, at), self.entry(second, len))
                && let (Some(a), Some(l)) = (self.number(a), self.number(l))
            {
                let (a, end) = (a as usize, (a as usize).saturating_add(l as usize).min(self.bytes.len()));
                if a >= 8 && a < end {
                    self.bytes[a..end].fill(0);
                }
            }
        }
        Some(())
    }
}

/// A photo's EXIF without its thumbnail, for an edit of it: Android shows that small picture where there is one, so the
/// edit would look unedited, and it would give away what was cropped or blurred.
pub fn without_thumbnail(mut exif: Vec<u8>) -> Vec<u8> {
    if let Some(mut t) = Tiff::new(&mut exif) {
        t.drop_thumbnail();
    }
    exif
}

/// The orientation a JPEG says (None: no EXIF or no tag).
pub fn read_orientation(path: &Path) -> Option<u16> {
    let mut exif = exif_of(path)?.to_vec();
    let t = Tiff::new(&mut exif)?;
    t.number(t.entry(t.u32(4)? as usize, 0x0112)?).map(|v| v as u16)
}

/// `src` edited by `stack`, full size, written to `out` as a JPEG.
pub fn export(src: &Path, stack: &EditStack, out: &Path) -> Result<(), Error> {
    export_image(&load_oriented(src)?, src, stack, out, QUALITY)
}

/// A picture with see-through parts (a cut-out): saved as PNG, which keeps them.
pub fn has_clear_parts(img: &RgbaImage) -> bool {
    img.pixels().any(|p| p[3] < 255)
}

/// `img` (an edit's base: the photo, or what an AI tool made of it) edited by `stack`, written to `out`: a JPEG of
/// `quality` with `exif_from`'s EXIF and colour profile, or a PNG if it has see-through parts (`out`'s extension is the caller's).
pub fn export_image(img: &RgbaImage, exif_from: &Path, stack: &EditStack, out: &Path, quality: u8) -> Result<(), Error> {
    write_image(render(img, stack, None), exif_from, color_profile(exif_from), out, quality)
}

/// A finished picture written to `out`: a JPEG of `quality` with `exif_from`'s EXIF (its orientation 1), or a PNG if it has
/// see-through parts; `profile`: the colour profile its pixels are in.
pub fn write_image(img: RgbaImage, exif_from: &Path, profile: Option<Vec<u8>>, out: &Path, quality: u8) -> Result<(), Error> {
    let tmp = out.with_extension("part");
    if has_clear_parts(&img) {
        let mut encoder = image::codecs::png::PngEncoder::new(std::io::BufWriter::new(std::fs::File::create(&tmp)?));
        if let Some(p) = profile {
            encoder.set_icc_profile(p)?;
        }
        img.write_with_encoder(encoder)?;
        std::fs::rename(tmp, out)?;
        return Ok(());
    }
    let src = exif_from;
    let rgb = DynamicImage::ImageRgba8(img).into_rgb8();
    let mut encoded = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut encoded, quality).encode_image(&rgb)?;
    let mut jpeg = Jpeg::from_bytes(encoded.into())?;
    if let Some(exif) = exif_of(src) {
        let mut exif = without_thumbnail(exif.to_vec());
        if let Some(mut t) = Tiff::new(&mut exif) {
            t.set_upright();
        }
        jpeg.set_exif(Some(exif.into()));
    }
    if let Some(p) = profile {
        jpeg.set_icc_profile(Some(p.into()));
    }
    metadata_first(&mut jpeg);
    let mut file = std::fs::File::create(&tmp)?;
    jpeg.encoder().write_to(&mut file)?;
    std::fs::rename(tmp, out)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory with a LONG orientation (6), then one with a three-byte thumbnail at 56.
    fn tiff() -> Vec<u8> {
        let mut v = b"MM\0*\0\0\0\x08".to_vec();
        let entry = |v: &mut Vec<u8>, tag: u16, value: u32| {
            v.extend(tag.to_be_bytes());
            v.extend([0, 4, 0, 0, 0, 1]);
            v.extend(value.to_be_bytes());
        };
        v.extend([0, 1]);
        entry(&mut v, 0x0112, 6);
        v.extend(26u32.to_be_bytes());
        v.extend([0, 2]);
        entry(&mut v, 0x0201, 56);
        entry(&mut v, 0x0202, 3);
        v.extend([0; 4]);
        v.extend([7, 7, 7, 9]);
        v
    }

    #[test]
    fn an_edits_exif_has_no_thumbnail() {
        let out = without_thumbnail(tiff());
        assert_eq!(out[22..26], [0; 4]);
        assert_eq!(out[56..], [0, 0, 0, 9]);
        assert_eq!(out[..22], tiff()[..22]);
        // nothing to drop, or not EXIF at all
        assert_eq!(without_thumbnail(out.clone()), out);
        assert_eq!(without_thumbnail(b"MM".to_vec()), b"MM");
    }

    #[test]
    fn a_long_orientation_is_set_upright() {
        let mut exif = tiff();
        let mut t = Tiff::new(&mut exif).unwrap();
        t.set_upright();
        assert_eq!(t.number(10), Some(1));
        assert_eq!(t.u16(12), Some(3));
    }
}
