use super::*;
#[cfg(test)]
use image::Rgb;
use image::{imageops, RgbImage};

// Lossless packaging of the supplied 75 x 75 icon. Decode just once and
// never advertise this UI placeholder as the song's SMTC cover.
fn default_cover() -> &'static RgbImage {
    static IMAGE: std::sync::OnceLock<RgbImage> = std::sync::OnceLock::new();
    IMAGE.get_or_init(|| {
        image::load_from_memory(include_bytes!("../../assets/AlbumArtSmall.png"))
            .expect("built-in cover")
            .into_rgb8()
    })
}

type Pixel = [u8; 3];
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tile {
    glyph: &'static str,
    fg: Color,
    bg: Color,
}

// One raster only. Details owns it, so a track change also drops its tiles.
pub(crate) struct ArtCache {
    width: u16,
    height: u16,
    quadrants: bool,
    tiles: Vec<Tile>,
}

fn rgb([r, g, b]: Pixel) -> Color {
    Color::Rgb(r, g, b)
}

// A terminal cell has two inks. Try all seven nontrivial partitions of its
// four samples. Complementary masks just exchange foreground and background.
// Bits from low to high are top left, top right, bottom left, bottom right.
fn quadrant(p: [Pixel; 4]) -> Tile {
    let mut best = Tile {
        glyph: " ",
        fg: rgb(p[0]),
        bg: rgb(p[0]),
    };
    if p.iter().all(|&c| c == p[0]) {
        return best;
    }
    let mut min_error = i32::MAX;
    for (bits, glyph) in [
        (3, "▀"),
        (5, "▌"),
        (1, "▘"),
        (2, "▝"),
        (4, "▖"),
        (7, "▛"),
        (6, "▞"),
    ] {
        let mut sums = [[0u16; 3]; 2];
        let mut count = [0u16; 2];
        for (i, pixel) in p.iter().enumerate() {
            let group = (bits >> i) & 1usize;
            count[group] += 1;
            for (dst, &c) in sums[group].iter_mut().zip(pixel) {
                *dst += u16::from(c);
            }
        }
        let mean = |g: usize| sums[g].map(|s| ((s + count[g] / 2) / count[g]) as u8);
        let colors = [mean(0), mean(1)];
        let mut error = 0;
        for (i, pixel) in p.iter().enumerate() {
            let ref_color = colors[(bits >> i) & 1usize];
            for ch in 0..3 {
                let diff = i32::from(pixel[ch]) - i32::from(ref_color[ch]);
                error += [2, 3, 1][ch] * diff * diff;
            }
        }
        if error < min_error {
            min_error = error;
            best = Tile {
                glyph,
                fg: rgb(colors[1]),
                bg: rgb(colors[0]),
            };
            if error == 0 {
                break;
            }
        }
    }
    best
}

// Character cells are roughly twice as tall as they are wide. Fit before
// taking two horizontal samples, or a circular label becomes an oval.
fn fit_art(bounds: Rect, img: &RgbImage) -> Rect {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || bounds.is_empty() {
        return Rect::default();
    }
    let aspect = 2. * w as f32 / h as f32;
    let cols = ((bounds.height as f32 * aspect).round() as u16).clamp(1, bounds.width);
    let rows = ((bounds.width as f32 / aspect).round() as u16).clamp(1, bounds.height);
    Rect::new(
        bounds.x + (bounds.width - cols) / 2,
        bounds.y + (bounds.height - rows) / 2,
        cols,
        rows,
    )
}

fn resample(img: &RgbImage, w: u32, h: u32) -> RgbImage {
    let mut out = imageops::resize(img, w, h, imageops::FilterType::Lanczos3);
    if img.width() > w && img.height() > h {
        // A light, bounded unsharp mask restores local contrast on small faces
        // and outlines. Leave flat areas and enlarged low-res originals alone.
        let soft = imageops::blur(&out, 0.8);
        for (pixel, low) in out.pixels_mut().zip(soft.pixels()) {
            for (c, b) in pixel.0.iter_mut().zip(low.0) {
                let delta = (i16::from(*c) - i16::from(b)) / 3;
                *c = (i16::from(*c) + delta.clamp(-12, 12)).clamp(0, 255) as u8;
            }
        }
    }
    out
}

impl ArtCache {
    fn new(width: u16, height: u16, quadrants: bool, img: &RgbImage) -> Self {
        let stride = if quadrants { 2 } else { 1 };
        let (w, h) = (u32::from(width) * stride, u32::from(height) * 2);
        let raster = resample(img, w, h);
        let mut tiles = Vec::with_capacity(usize::from(width) * usize::from(height));
        for y in (0..h).step_by(2) {
            for x in (0..w).step_by(stride as usize) {
                let top = raster.get_pixel(x, y).0;
                let bottom = raster.get_pixel(x, y + 1).0;
                tiles.push(if quadrants {
                    quadrant([
                        top,
                        raster.get_pixel(x + 1, y).0,
                        bottom,
                        raster.get_pixel(x + 1, y + 1).0,
                    ])
                } else {
                    Tile {
                        glyph: "▀",
                        fg: rgb(top),
                        bg: rgb(bottom),
                    }
                })
            }
        }
        Self {
            width,
            height,
            quadrants,
            tiles,
        }
    }
}

impl Paint<'_> {
    pub(super) fn art(&mut self, bounds: Rect, a: &mut App) {
        if a.details_rx.is_some() && a.details.art.is_none() && a.details.rendered.is_none() {
            // First load: no confirmed cover or fallback has been drawn yet.
            return;
        }
        let img = a.details.art.as_deref().unwrap_or_else(|| default_cover());
        let r = fit_art(bounds, img);
        if r.is_empty() {
            return;
        }
        let quad = a.config.cover_quadrants;
        let cache = &mut a.details.rendered;
        if !cache
            .as_ref()
            .is_some_and(|c| (c.width, c.height, c.quadrants) == (r.width, r.height, quad))
        {
            *cache = Some(ArtCache::new(r.width, r.height, quad, img));
        }
        let Some(c) = cache.as_ref() else {
            return;
        };
        for (y, row) in (r.y..r.bottom()).zip(c.tiles.chunks(r.width as usize)) {
            for (x, tile) in (r.x..r.right()).zip(row) {
                self.b[(x, y)]
                    .set_symbol(tile.glyph)
                    .set_fg(tile.fg)
                    .set_bg(tile.bg);
            }
        }
    }

    pub(super) fn cover_preview(&mut self, a: &mut App) {
        let area = Rect::new(0, 0, self.w, self.h);
        self.hit(area, Action::Back);
        self.art(Rect::new(1, 1, self.w - 2, self.h - 2), a);
        let heading = if let Some(i) = a.current {
            let s = &a.songs[i];
            format!("{}   ·   {}", s.title, s.artist)
        } else {
            "RPlayer".to_owned()
        };
        self.center(4, 0, self.w - 8, &heading, TEXT, true);
        if let Some(id) = a.current {
            self.star(a, id, 2, 0, true);
        }
        let hint = if self.w >= 64 {
            "Z / Esc 返回     空格 播放或暂停     P / N 切歌"
        } else {
            "Z / Esc 返回"
        };
        let text = if !a.message.is_empty() {
            a.message.as_str()
        } else {
            hint
        };
        self.center(0, self.h - 1, self.w, text, self.c, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_two_color_quadrant_pattern_survives() {
        let ink = [227, 106, 80];
        let ground = [16, 46, 68];
        for mask in 0..16u8 {
            let pixels = std::array::from_fn(|i| if mask & (1 << i) != 0 { ink } else { ground });
            let t = quadrant(pixels);
            let bits = [" ", "▘", "▝", "▀", "▖", "▌", "▞", "▛"]
                .iter()
                .position(|&s| s == t.glyph)
                .unwrap();
            assert_eq!(t.glyph.width(), 1);
            for (i, &p) in pixels.iter().enumerate() {
                assert_eq!(if bits & (1 << i) == 0 { t.bg } else { t.fg }, rgb(p));
            }
        }
    }

    #[test]
    fn fit_uses_cell_aspect_and_centers_without_cropping() {
        let bounds = Rect::new(5, 4, 42, 13);
        let fit = |w, h| fit_art(bounds, &RgbImage::new(w, h));
        assert_eq!(fit(90, 90), Rect::new(13, 4, 26, 13));
        assert_eq!(fit(90, 180), Rect::new(19, 4, 13, 13));
        assert_eq!(fit(420, 100), Rect::new(5, 8, 42, 5));
        assert_eq!(fit(1, 512).width, 1);
        assert_eq!(fit(512, 1).height, 1);
        assert!(fit(0, 1).is_empty());
    }

    #[test]
    fn shrinking_stripes_averages_instead_of_skipping_every_light_line() {
        let stripes =
            RgbImage::from_fn(128, 128, |x, _| Rgb([if x % 2 == 0 { 0 } else { 255 }; 3]));
        let tiny = resample(&stripes, 16, 8);
        for c in tiny.pixels() {
            assert!((110..=145).contains(&c[0]), "{c:?}");
        }
    }

    #[test]
    fn cache_reused_between_frames_and_rebuilt_on_size_mode_and_track_change() {
        let mut a = App::default();
        a.details.art = Some(RgbImage::from_pixel(32, 32, Rgb([200, 20, 20])).into());
        let r = Rect::new(0, 0, 42, 13);
        let mut b = Buffer::empty(r);
        let mut p = Paint {
            b: &mut b,
            w: 42,
            h: 13,
            c: TEXT,
            sel: BAR,
            hits: vec![],
        };
        p.art(r, &mut a);
        let ptr = a.details.rendered.as_ref().unwrap().tiles.as_ptr();
        for _ in 0..5 {
            p.art(r, &mut a);
            let cached = a.details.rendered.as_ref().unwrap();
            assert_eq!(cached.tiles.as_ptr(), ptr);
            assert_eq!((cached.width, cached.height), (26, 13));
        }
        a.config.cover_quadrants = false;
        p.art(r, &mut a);
        assert!(a
            .details
            .rendered
            .as_ref()
            .unwrap()
            .tiles
            .iter()
            .all(|t| t.glyph == "▀"));
        p.art(Rect::new(0, 0, 12, 6), &mut a);
        assert_eq!(a.details.rendered.as_ref().unwrap().tiles.len(), 72);
        a.details = Details::default();
        a.details.art = Some(RgbImage::from_pixel(32, 32, Rgb([0, 20, 180])).into());
        p.art(r, &mut a);
        assert_eq!(p.b[(10, 3)].bg, Color::Rgb(0, 20, 180));
    }
}
