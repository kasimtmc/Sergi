//! Motion photos: a photo with a short video after it in the same file. Google's way (Pixel, Xiaomi, newer Samsung):
//! the photo's XMP says so and how long the video is, at the file's end; HEIC: an `mpvd` box holds it; Samsung's older
//! way: a directory at the file's end (SEF) points to it.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::Path;

/// Where the video is in the photo's file, none if it has none. A few short reads, whatever the file's size.
pub fn motion_video(path: &Path) -> Option<Range<u64>> {
    let mut file = File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    find(&mut file, size)
}

fn find<R: Read + Seek>(file: &mut R, size: u64) -> Option<Range<u64>> {
    let mut head = [0u8; 12];
    read_at(file, 0, &mut head)?;
    let video = if head.starts_with(&[0xff, 0xd8]) {
        jpeg_xmp(file)
            .and_then(|xmp| length_in_xmp(&xmp))
            .and_then(|length| Some(size.checked_sub(length)?..size))
            .filter(|v| is_video(file, v))
            .or_else(|| samsung(file, size))
    } else if &head[4..8] == b"ftyp" {
        heic(file, size)
    } else {
        None
    }?;
    is_video(file, &video).then_some(video)
}

fn read_at<R: Read + Seek>(file: &mut R, at: u64, to: &mut [u8]) -> Option<()> {
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(to).ok()
}

/// An MP4 starts there.
fn is_video<R: Read + Seek>(file: &mut R, video: &Range<u64>) -> bool {
    let mut head = [0u8; 8];
    video.end.saturating_sub(video.start) > 8 && read_at(file, video.start, &mut head).is_some() && &head[4..] == b"ftyp"
}

/// A JPEG's XMP: one of the segments before its picture.
fn jpeg_xmp<R: Read + Seek>(file: &mut R) -> Option<String> {
    const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
    let mut at = 2;
    loop {
        let mut head = [0u8; 4];
        read_at(file, at, &mut head)?;
        let length = u16::from_be_bytes([head[2], head[3]]) as usize;
        // (0xda: the picture starts)
        if head[0] != 0xff || head[1] == 0xda || length < 2 {
            return None;
        }
        if head[1] == 0xe1 && length > XMP.len() + 2 {
            let mut body = vec![0u8; length - 2];
            read_at(file, at + 4, &mut body)?;
            if body.starts_with(XMP) {
                return Some(String::from_utf8_lossy(&body[XMP.len()..]).into_owned());
            }
        }
        at += 2 + length as u64;
    }
}

/// `name="value"` or `<name>value</name>` in the XMP, whatever `name`'s prefix.
fn value<'a>(xmp: &'a str, name: &str) -> Option<&'a str> {
    xmp.match_indices(name).find_map(|(i, _)| {
        if !xmp[..i].ends_with(':') {
            return None;
        }
        let rest = xmp[i + name.len()..].trim_start();
        if let Some(element) = rest.strip_prefix('>') {
            return element.split('<').next().map(str::trim);
        }
        let quoted = rest.strip_prefix('=')?.trim_start();
        let quote = quoted.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        quoted[1..].split(quote).next()
    })
}

/// How long the video at the file's end is, if the XMP says the photo has one.
fn length_in_xmp(xmp: &str) -> Option<u64> {
    if value(xmp, "MotionPhoto") != Some("1") && value(xmp, "MicroVideo") != Some("1") {
        return None;
    }
    // the container's items: the video's own length (each item is an element with its Semantic and Length)
    let item = xmp.split("<rdf:li").find(|li| value(li, "Semantic") == Some("MotionPhoto"));
    item.and_then(|li| value(li, "Length")).or_else(|| value(xmp, "MicroVideoOffset"))?.parse().ok().filter(|l| *l > 0)
}

/// An HEIC's `mpvd` box (one of the file's own).
fn heic<R: Read + Seek>(file: &mut R, size: u64) -> Option<Range<u64>> {
    let mut at = 0u64;
    while at < size {
        let mut head = [0u8; 8];
        read_at(file, at, &mut head)?;
        let (mut length, mut before) = (u32::from_be_bytes(head[..4].try_into().unwrap()) as u64, 8);
        if length == 1 {
            let mut long = [0u8; 8];
            read_at(file, at + 8, &mut long)?;
            (length, before) = (u64::from_be_bytes(long), 16);
        } else if length == 0 {
            length = size - at;
        }
        let end = at.checked_add(length).filter(|e| *e <= size && length >= before)?;
        if &head[4..] == b"mpvd" {
            return Some(at + before..end);
        }
        at = end;
    }
    None
}

/// Samsung's directory at the file's end: "SEFH", a version, a count, an entry of 12 bytes each (its kind, how far
/// before the directory its data is, how long), the directory's length, "SEFT".
fn samsung<R: Read + Seek>(file: &mut R, size: u64) -> Option<Range<u64>> {
    const MOTION: u16 = 0x0a30;
    let u32_at = |b: &[u8], i: usize| Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?));
    let mut tail = [0u8; 8];
    read_at(file, size.checked_sub(8)?, &mut tail)?;
    if &tail[4..] != b"SEFT" {
        return None;
    }
    let length = u32_at(&tail, 0)?;
    let start = size.checked_sub(8 + length as u64)?;
    let mut directory = vec![0u8; length.min(64 * 1024) as usize];
    read_at(file, start, &mut directory)?;
    if !directory.starts_with(b"SEFH") {
        return None;
    }
    let entry = directory.get(12..)?.chunks_exact(12).take(u32_at(&directory, 8)? as usize).find(|e| u16::from_le_bytes([e[2], e[3]]) == MOTION)?;
    let data = start.checked_sub(u32_at(entry, 4)? as u64)?;
    // (its data: 4 bytes, its name's length, its name, then the video)
    let mut named = [0u8; 8];
    read_at(file, data, &mut named)?;
    Some(data + 8 + u32_at(&named, 4)? as u64..data + u32_at(entry, 8)? as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const VIDEO: &[u8] = b"\0\0\0\x18ftypmp42 and the rest";

    fn look(file: Vec<u8>) -> Option<Vec<u8>> {
        let size = file.len() as u64;
        let found = find(&mut Cursor::new(&file), size)?;
        Some(file[found.start as usize..found.end as usize].to_vec())
    }

    fn jpeg(xmp: &str) -> Vec<u8> {
        let body = [b"http://ns.adobe.com/xap/1.0/\0", xmp.as_bytes()].concat();
        let length = (body.len() as u16 + 2).to_be_bytes();
        [&[0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 1, 0xff, 0xe1][..], &length, &body, &[0xff, 0xda, 0, 2], b"the picture"].concat()
    }

    #[test]
    fn googles_container_and_the_older_micro_video() {
        let n = VIDEO.len();
        let new = format!(
            r#"<rdf:Description GCamera:MotionPhoto="1" GCamera:MotionPhotoVersion="1"><rdf:li><Container:Item Item:Semantic="GainMap" Item:Length="7"/></rdf:li><rdf:li><Container:Item Item:Semantic="MotionPhoto" Item:Length="{n}"/></rdf:li>"#
        );
        assert_eq!(look([jpeg(&new), b"gainmap".to_vec(), VIDEO.to_vec()].concat()).as_deref(), Some(VIDEO));
        let old = format!(r#"GCamera:MicroVideoVersion="1" GCamera:MicroVideo="1" GCamera:MicroVideoOffset="{n}""#);
        assert_eq!(look([jpeg(&old), VIDEO.to_vec()].concat()).as_deref(), Some(VIDEO));
        let elements = format!("<GCamera:MicroVideo>1</GCamera:MicroVideo><GCamera:MicroVideoOffset>{n}</GCamera:MicroVideoOffset>");
        assert_eq!(look([jpeg(&elements), VIDEO.to_vec()].concat()).as_deref(), Some(VIDEO));
    }

    #[test]
    fn a_plain_photo_and_one_whose_video_was_cut_off_have_none() {
        assert_eq!(look(jpeg(r#"<Container:Item Item:Semantic="GainMap" Item:Length="7"/>"#)), None);
        assert_eq!(look(jpeg(r#"GCamera:MicroVideo="1" GCamera:MicroVideoOffset="20""#)), None);
        assert_eq!(look(jpeg(r#"GCamera:MicroVideo="1" GCamera:MicroVideoOffset="99999""#)), None);
        assert_eq!(look(b"\x89PNG\r\n\x1a\n and more".to_vec()), None);
        assert_eq!(look(Vec::new()), None);
    }

    #[test]
    fn an_heics_box() {
        let boxed = |kind: &[u8], body: &[u8]| [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat();
        let photo = [boxed(b"ftyp", b"heicmif1"), boxed(b"mdat", b"picture")].concat();
        assert_eq!(look(photo.clone()), None);
        assert_eq!(look([photo, boxed(b"mpvd", VIDEO)].concat()).as_deref(), Some(VIDEO));
    }

    #[test]
    fn samsungs_directory() {
        let data = [&[0, 0, 0x30, 0x0a][..], &16u32.to_le_bytes(), b"MotionPhoto_Data", VIDEO].concat();
        let length = (data.len() as u32).to_le_bytes();
        let directory = [&b"SEFH"[..], &107u32.to_le_bytes(), &1u32.to_le_bytes(), &[0, 0, 0x30, 0x0a], &length, &length].concat();
        let file = [jpeg(""), data, directory.clone(), (directory.len() as u32).to_le_bytes().to_vec(), b"SEFT".to_vec()].concat();
        assert_eq!(look(file).as_deref(), Some(VIDEO));
    }
}
