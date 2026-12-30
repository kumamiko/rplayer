use super::*;
use pinyin::ToPinyin;
#[derive(Default)]
pub struct Initials {
    data: String,
    ends: Vec<(usize, usize)>,
}
impl Initials {
    fn build(&mut self, songs: &[Song], masks: &mut [u64]) {
        self.data.clear();
        self.ends.clear();
        for (s, mask) in songs.iter().zip(masks) {
            let begin = self.data.len();
            let mut mid = 0;
            for (i, t) in [&s.title, &s.artist].into_iter().enumerate() {
                if i == 1 {
                    mid = self.data.len()
                }
                let start = self.data.len();
                let mut converted = false;
                for c in t.chars() {
                    if let Some(p) = c.to_pinyin() {
                        self.data.push(p.plain().as_bytes()[0] as char);
                        converted = true
                    } else if c.is_ascii_alphanumeric() {
                        self.data.push(c.to_ascii_lowercase())
                    }
                }
                if !converted {
                    self.data.truncate(start)
                }
            }
            *mask |= App::byte_mask(&self.data[begin..]);
            self.ends.push((mid, self.data.len()));
        }
    }
    fn matches(&self, i: usize, q: &str, both: bool) -> bool {
        let (mid, end) = self.ends[i];
        let start = if i == 0 { 0 } else { self.ends[i - 1].1 };
        (both && self.data[start..mid].contains(q)) || self.data[mid..end].contains(q)
    }
}

impl App {
    // A compact rejection filter. Every byte of a real match must occur in
    // the folded source. Collisions just fall through to the exact check.
    fn byte_mask(text: &str) -> u64 {
        // Reserve distinct slots for letters and digits, so e.g. a CJK
        // continuation byte cannot make a missing ASCII letter look present.
        text.bytes().fold(0, |bits, b| {
            let bit = match b {
                b'a'..=b'z' => b - b'a',
                b'0'..=b'9' => 26 + b - b'0',
                _ => 36 + b % 28,
            };
            bits | (1u64 << bit)
        })
    }

    pub(super) fn refresh_view(&mut self) {
        self.refresh_matches();
        if self.view == View::Favorites {
            self.filtered_indices
                .retain(|&i| self.favorites.contains(&self.songs[i].path));
        }
    }

    fn refresh_matches(&mut self) {
        self.filtered_indices.clear();
        let order = if self.view == View::Favorites && self.external_count > 0 {
            &self.combined_order
        } else {
            &self.sorted_indices
        };
        if self.search_query.is_empty() {
            self.filtered_indices.extend_from_slice(order);
            return;
        }
        let query = self.search_query.to_lowercase();
        let mode = self.search_mode;
        let songs = &self.songs;
        // Han and kana are unchanged by lowercasing. Other input keeps Unicode casing.
        let literal = query.chars().all(|c| {
            matches!(c as u32,
            0x3040..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff)
        });
        let matches = |text: &str| {
            if literal {
                text.contains(&query)
            } else {
                text.to_lowercase().contains(&query)
            }
        };
        // Scan contiguous metadata first. Walking songs in display order is costly
        // when titles are unrelated to the directory traversal order.
        self.search_hits.resize(songs.len(), 0);
        let mask = Self::byte_mask(&query);
        let check_mask = matches!(mode, SearchMode::TitleArtist | SearchMode::Artist);
        let phonetic = check_mask
            && self.config.pinyin
            && query.len() >= 2
            && query.bytes().all(|b| b.is_ascii_alphanumeric());
        if phonetic && self.initials.ends.len() != songs.len() {
            self.initials.build(songs, &mut self.title_artist_masks)
        }
        for (i, (hit, song)) in self.search_hits.iter_mut().zip(songs.iter()).enumerate() {
            if check_mask && (self.title_artist_masks[i] & mask) != mask {
                *hit = 0;
                continue;
            }
            if phonetic
                && self
                    .initials
                    .matches(i, &query, mode == SearchMode::TitleArtist)
            {
                *hit = 1;
                continue;
            }
            *hit = u8::from(match mode {
                SearchMode::TitleArtist => matches(&song.title) || matches(&song.artist),
                SearchMode::Artist => matches(&song.artist),
                SearchMode::Album => matches(&song.album),
                SearchMode::Filename => std::path::Path::new(&song.path)
                    .file_name()
                    .and_then(|f| f.to_str())
                    .is_some_and(matches),
            });
        }
        let hits = &self.search_hits;
        self.filtered_indices
            .extend(order.iter().copied().filter(|&i| hits[i] != 0));
    }

    pub fn apply_filter(&mut self) {
        self.refresh_view();
        self.selected_index = 0;
        self.scroll_offset = 0;
    }

    pub fn sort_songs(&mut self) {
        let songs = &self.songs;
        let sort = self.sort_mode;
        self.title_artist_masks.clear();
        self.title_artist_masks.reserve(songs.len());
        // Normalize once per song. The final index breaks ties in the original
        // directory order and keeps the result stable even with an unstable sort.
        let mut keys = Vec::with_capacity(songs.len());
        for (i, song) in songs.iter().enumerate() {
            let title = song.title.to_lowercase();
            let artist = song.artist.to_lowercase();
            let mut mask = Self::byte_mask(&title) | Self::byte_mask(&artist);
            if self.initials.ends.len() == songs.len() {
                let start = if i == 0 {
                    0
                } else {
                    self.initials.ends[i - 1].1
                };
                mask |= Self::byte_mask(&self.initials.data[start..self.initials.ends[i].1])
            }
            self.title_artist_masks.push(mask);
            let key = match sort {
                SortMode::Title => (title, artist, i),
                SortMode::Artist => (artist, title, i),
                SortMode::Album => (song.album.to_lowercase(), title, i),
                SortMode::Folder => (
                    std::path::Path::new(&song.path)
                        .parent()
                        .and_then(|p| p.to_str())
                        .unwrap_or("")
                        .to_lowercase(),
                    title,
                    i,
                ),
            };
            keys.push(key);
        }
        keys.sort_unstable();
        self.sorted_indices.clear();
        self.combined_order.clear();
        let local = self.local_count();
        if self.external_count > 0 {
            self.combined_order.extend(keys.iter().map(|v| v.2));
        }
        self.sorted_indices
            .extend(keys.into_iter().map(|(_, _, i)| i).filter(|&i| i < local));
        self.refresh_view();
    }
}
