//! Identifies uploaded media from its leading bytes. The browser's claimed
//! content type is never trusted: only these formats are accepted, and the
//! MIME type we later serve comes from here, so an upload can never be served
//! back as HTML or SVG.

use crate::enums::AssetType;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Media {
    pub mime: &'static str,
    pub asset_type: AssetType,
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

pub fn sniff(b: &[u8]) -> Option<Media> {
    let image = |mime| Some(Media { mime, asset_type: AssetType::Image });
    let video = |mime| Some(Media { mime, asset_type: AssetType::Video });
    if b.starts_with(PNG) {
        image("image/png")
    } else if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        image("image/jpeg")
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        image("image/gif")
    } else if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        image("image/webp")
    } else if b.len() >= 12 && &b[4..8] == b"ftyp" {
        video(if &b[8..10] == b"qt" { "video/quicktime" } else { "video/mp4" })
    } else if b.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        video("video/webm")
    } else {
        None
    }
}

/// Pixel size of a PNG, GIF, JPEG or WebP image, when the header is readable.
pub fn image_size(mime: &str, b: &[u8]) -> Option<(i32, i32)> {
    match mime {
        "image/png" => Some((be32(b, 16)?, be32(b, 20)?)),
        "image/gif" => Some((le16(b, 6)?, le16(b, 8)?)),
        "image/jpeg" => jpeg_size(b),
        "image/webp" => webp_size(b),
        _ => None,
    }
    .filter(|&(w, h)| w > 0 && h > 0)
}

fn be32(b: &[u8], at: usize) -> Option<i32> {
    let s: [u8; 4] = b.get(at..at + 4)?.try_into().ok()?;
    i32::try_from(u32::from_be_bytes(s)).ok()
}

fn le16(b: &[u8], at: usize) -> Option<i32> {
    let s: [u8; 2] = b.get(at..at + 2)?.try_into().ok()?;
    Some(i32::from(u16::from_le_bytes(s)))
}

fn be16(b: &[u8], at: usize) -> Option<i32> {
    let s: [u8; 2] = b.get(at..at + 2)?.try_into().ok()?;
    Some(i32::from(u16::from_be_bytes(s)))
}

fn le24(b: &[u8], at: usize) -> Option<i32> {
    let s = b.get(at..at + 3)?;
    Some(i32::from(s[0]) | i32::from(s[1]) << 8 | i32::from(s[2]) << 16)
}

/// Walks JPEG segments to the first start-of-frame marker.
fn jpeg_size(b: &[u8]) -> Option<(i32, i32)> {
    let mut i = 2;
    while i + 9 < b.len() {
        if b[i] != 0xFF {
            return None;
        }
        let marker = b[i + 1];
        let is_sof = matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
        if is_sof {
            return Some((be16(b, i + 7)?, be16(b, i + 5)?));
        }
        i += 2 + usize::try_from(be16(b, i + 2)?).ok()?;
    }
    None
}

fn webp_size(b: &[u8]) -> Option<(i32, i32)> {
    match b.get(12..16)? {
        b"VP8X" => Some((le24(b, 24)? + 1, le24(b, 27)? + 1)),
        b"VP8 " => Some((le16(b, 26)? & 0x3FFF, le16(b, 28)? & 0x3FFF)),
        b"VP8L" => {
            let s: [u8; 4] = b.get(21..25)?.try_into().ok()?;
            let v = u32::from_le_bytes(s);
            let w = i32::try_from(v & 0x3FFF).ok()? + 1;
            let h = i32::try_from((v >> 14) & 0x3FFF).ok()? + 1;
            Some((w, h))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sniffs_known_formats_only() {
        let mut png = PNG.to_vec();
        png.extend_from_slice(&[0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 1, 44, 0, 0, 0, 250]);
        assert_eq!(sniff(&png).map(|m| m.mime), Some("image/png"));
        assert_eq!(image_size("image/png", &png), Some((300, 250)));
        let gif = b"GIF89a\x40\x01\xFA\x00rest";
        assert_eq!(sniff(gif).map(|m| m.mime), Some("image/gif"));
        assert_eq!(image_size("image/gif", gif), Some((320, 250)));
        assert_eq!(sniff(b"\0\0\0\x18ftypisom").map(|m| m.asset_type), Some(AssetType::Video));
        assert!(sniff(b"<svg xmlns='http://www.w3.org/2000/svg'>").is_none());
        assert!(sniff(b"<html><script>").is_none());
    }

    #[test]
    fn jpeg_size_reads_sof() {
        let jpg = [
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00, // APP0, length 4
            0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01, 0xB4, 0x01, 0x0E, 0x03, 0, 0, 0, 0,
        ];
        assert_eq!(image_size("image/jpeg", &jpg), Some((270, 436)));
    }
}
