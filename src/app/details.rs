use crate::lyrics::LyricsManager;
use image::{ImageReader, Limits, Rgb, RgbImage};
use lofty::{config::ParseOptions, picture::PictureType, prelude::*, probe::Probe};
use std::path::Path;

#[derive(Default)]
pub struct Details {
    pub lyrics: LyricsManager,
    pub art: Option<std::sync::Arc<RgbImage>>,
    // Replaced with the decoded image on every track change.
    pub(crate) rendered: Option<crate::ui::ArtCache>,
}
impl Details {
    pub fn load(path: &str, album: &str, cover: bool) -> Self {
        let mut lyrics = LyricsManager::new();
        lyrics.load(path);
        let art = if cover {
            find_cover(Path::new(path), album)
        } else {
            None
        };
        Self {
            lyrics,
            art: art.map(std::sync::Arc::new),
            rendered: None,
        }
    }
}
fn decode(bytes: &[u8]) -> Option<RgbImage> {
    if bytes.len() > 12 * 1024 * 1024 {
        return None;
    }
    let mut reader = ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(48 * 1024 * 1024);
    reader.limits(limits);
    let decoded = reader.decode().ok()?;
    // Bound retained memory, but never enlarge a small source before display.
    let decoded = if decoded.width().max(decoded.height()) > 512 {
        decoded.thumbnail(512, 512)
    } else {
        decoded
    };
    if !decoded.color().has_alpha() {
        return Some(decoded.into_rgb8());
    }
    let rgba = decoded.into_rgba8();
    Some(RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let mix = |c: u8, bg: u16| {
            let alpha = u16::from(a);
            ((u16::from(c) * alpha + bg * (255 - alpha) + 127) / 255) as u8
        };
        Rgb([mix(r, 20), mix(g, 30), mix(b, 36)])
    }))
}
// Look up explicit filenames only. Album names are untrusted tag data, so
// they must be a single filename stem, never an absolute or relative path.
fn image_named(dir: &Path, stem: &std::ffi::OsStr) -> Option<RgbImage> {
    for ext in [".jpg", ".jpeg", ".png"] {
        let mut name = stem.to_owned();
        name.push(ext);
        let file = dir.join(name);
        if file
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() <= 12 * 1024 * 1024)
        {
            if let Some(img) = std::fs::read(&file).ok().and_then(|b| decode(&b)) {
                return Some(img);
            }
        }
    }
    None
}

fn find_cover(path: &Path, album: &str) -> Option<RgbImage> {
    let dir = path.parent()?;
    if let Some(img) = image_named(dir, path.file_stem()?).or_else(|| embedded(path)) {
        return Some(img);
    }
    let album = album.trim();
    if !album.is_empty() && !album.contains(['/', '\\', ':']) && album != "." && album != ".." {
        if let Some(img) = image_named(dir, album.as_ref()) {
            return Some(img);
        }
    }
    let names = [
        "cover",
        "folder",
        "front",
        "album",
        "AlbumArt",
        "AlbumArtSmall",
        #[cfg(not(windows))]
        "Cover",
        #[cfg(not(windows))]
        "Folder",
        #[cfg(not(windows))]
        "Front",
    ];
    names
        .iter()
        .find_map(|name| image_named(dir, name.as_ref()))
}

fn embedded(path: &Path) -> Option<RgbImage> {
    let file = Probe::open(path)
        .ok()?
        .options(ParseOptions::new().read_properties(false))
        .read()
        .ok()?;
    // A tag may list a tiny file icon or a back cover before the front.
    let pictures = file.tags().iter().flat_map(|tag| tag.pictures());
    for front in [true, false] {
        for pic in pictures
            .clone()
            .filter(|p| (p.pic_type() == PictureType::CoverFront) == front)
        {
            if let Some(img) = decode(pic.data()) {
                return Some(img);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_album_precedes_generic_and_broken_images_fall_through() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("音乐");
        std::fs::create_dir(&dir).unwrap();
        let track = dir.join("1.1.flac");
        let put = |s: &str, width| RgbImage::new(width, 4).save(dir.join(s)).unwrap();
        let width = |album| find_cover(&track, album).map(|img| img.width());
        RgbImage::new(10, 4)
            .save(temp.path().join("outside.png"))
            .unwrap();
        assert_eq!(width("../outside"), None);
        put("AlbumArtSmall.jpg", 11);
        assert_eq!(width("CD.2"), Some(11));
        put("folder.png", 12);
        put("cover.png", 13);
        assert_eq!(width("CD.2"), Some(13));
        put("CD.2.jpeg", 14);
        assert_eq!(width("CD.2"), Some(14));
        put("1.1.jpg", 15);
        assert_eq!(width("CD.2"), Some(15));
        std::fs::write(dir.join("1.1.jpg"), b"invalid").unwrap();
        assert_eq!(width("CD.2"), Some(14));
    }
}
