use super::*;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::TestBackend;
use std::hint::black_box;
use std::sync::Arc;

fn song(title: &str) -> Song {
    Song {
        title: title.to_string(),
        artist: "Art".into(),
        album: "EP".into(),
        path: format!("/fake/{title}.flac"),
        mtime: 123,
        duration: Duration::from_secs(200),
    }
}

fn fixture() -> App {
    let mut a = App::default();
    a.songs = vec![song("Zoo"), song("Bee"), song("Alpha")].into();
    a.filtered_indices = (0..a.songs.len()).collect();
    a.sort_songs();
    a.queue = a.sorted_indices.clone();
    a
}

fn input(a: &mut App, key: KeyCode) {
    a.key(KeyEvent::new(key, KeyModifiers::NONE))
}

#[test]
fn seek_before_playback_is_safe() {
    let mut a = fixture();
    input(&mut a, KeyCode::Char('h'));
    input(&mut a, KeyCode::Char('l'));
    assert!(a.current.is_none());
}

#[test]
fn backspacing_last_character_resets_list() {
    let mut a = fixture();
    input(&mut a, KeyCode::Char('/'));
    input(&mut a, KeyCode::Char('z'));
    assert_eq!(a.filtered_indices, [0]);
    input(&mut a, KeyCode::Backspace);
    assert_eq!(a.filtered_indices, [2, 1, 0]);
}

#[test]
fn clear_preserves_sort() {
    let mut a = fixture();
    for c in ['/', 'z'] {
        input(&mut a, KeyCode::Char(c));
    }
    input(&mut a, KeyCode::Enter);
    input(&mut a, KeyCode::Char('F'));
    assert_eq!(a.filtered_indices, [2, 1, 0]);
}

#[test]
fn escape_preserves_sort() {
    let mut a = fixture();
    for c in ['/', 'z'] {
        input(&mut a, KeyCode::Char(c));
    }
    input(&mut a, KeyCode::Esc);
    assert_eq!(a.filtered_indices, [2, 1, 0]);
}

#[test]
fn moving_caret_keeps_selection() {
    let mut a = fixture();
    for c in ['/', 'a'] {
        input(&mut a, KeyCode::Char(c));
    }
    a.selected_index = 2;
    input(&mut a, KeyCode::Left);
    assert_eq!(a.selected_index, 2);
}

#[test]
fn cjk_library_path_renders() {
    let mut a = fixture();
    a.mode = Mode::Library;
    a.config.recent.push(crate::config::Recent {
        folder: format!("D:/{}", "曲".repeat(45)),
        count: 3,
        ..Default::default()
    });
    let mut t = Terminal::new(TestBackend::new(60, 15)).unwrap();
    t.draw(|f| Ui::render(f, &mut a)).unwrap();
}

#[test]
fn exact_width_title_survives() {
    assert_eq!(
        crate::ui::utils::truncate_to_width("入夜之前", 8),
        "入夜之前"
    );
    assert_eq!(crate::ui::utils::truncate_to_width("EP", 2), "EP");
}

#[test]
fn tiny_terminal_does_not_overflow() {
    let mut a = fixture();
    for w in [1, 12, 24, 26, 27, 45, 60, 80, 120] {
        let mut t = Terminal::new(TestBackend::new(w, 12)).unwrap();
        t.draw(|f| Ui::render(f, &mut a)).unwrap();
    }
}

#[test]
fn shrinking_height_keeps_focus_visible() {
    let mut a = fixture();
    a.songs = (0..50)
        .map(|i| song(&i.to_string()))
        .collect::<Vec<_>>()
        .into();
    a.filtered_indices = (0..50).collect();
    a.selected_index = 16;
    let mut t = Terminal::new(TestBackend::new(80, 14)).unwrap();
    t.draw(|f| Ui::render(f, &mut a)).unwrap();
    assert!(a.selected_index < a.scroll_offset + a.playlist_visible_height);
}

#[test]
fn invalid_subseconds_are_ignored_safely() {
    let _ = crate::lyrics::parse_lrc("[00:02.秒]test");
}

#[test]
fn disconnected_worker_ends_scanning() {
    let mut a = fixture();
    let (tx, rx) = mpsc::channel();
    drop(tx);
    a.scan = Some(Scan {
        rx,
        cancelled: Default::default(),
    });
    a.poll_scan();
    assert!(a.scan.is_none());
}

#[test]
fn ordering_matches_reference_in_four_modes() {
    let mut a = fixture();
    let songs = Arc::make_mut(&mut a.songs);
    songs.extend([song("Alpha"), song("alpha"), song("今夜"), song("cC")]);
    songs[0].artist = "z".into();
    songs[4].album = "OFF".into();
    songs[3].path = "/b/y.FLAC".into();
    for sort in [
        SortMode::Title,
        SortMode::Artist,
        SortMode::Album,
        SortMode::Folder,
    ] {
        a.sort_mode = sort;
        a.search_query.clear();
        a.filtered_indices = (0..a.songs.len()).collect();
        a.sort_songs();
        for field in [
            SearchMode::TitleArtist,
            SearchMode::Artist,
            SearchMode::Album,
            SearchMode::Filename,
        ] {
            a.search_mode = field;
            for q in ["", "a", "夜", "o", "Y.f", "zz"] {
                a.search_query = q.to_owned();
                a.apply_filter();
                let mut expected: Vec<usize> = (0..a.songs.len())
                    .filter(|&i| {
                        let s = &a.songs[i];
                        let q = q.to_lowercase();
                        let has = |x: &str| x.to_lowercase().contains(&q);
                        match field {
                            SearchMode::TitleArtist => has(&s.title) || has(&s.artist),
                            SearchMode::Album => has(&s.album),
                            SearchMode::Artist => has(&s.artist),
                            SearchMode::Filename => has(std::path::Path::new(&s.path)
                                .file_name()
                                .unwrap()
                                .to_str()
                                .unwrap()),
                        }
                    })
                    .collect();
                expected.sort_by_cached_key(|&i| {
                    let s = &a.songs[i];
                    let (u, v) = match sort {
                        SortMode::Title => (&s.title[..], &s.artist),
                        SortMode::Artist => (&s.artist[..], &s.title),
                        SortMode::Album => (&s.album[..], &s.title),
                        SortMode::Folder => (
                            std::path::Path::new(&s.path)
                                .parent()
                                .unwrap()
                                .to_str()
                                .unwrap(),
                            &s.title,
                        ),
                    };
                    (u.to_lowercase(), v.to_lowercase())
                });
                assert_eq!(a.filtered_indices, expected, "{sort:?} {field:?} {q}");
            }
        }
    }
}

fn fake_result(a: &mut App, songs: Songs) {
    let (tx, rx) = mpsc::channel();
    a.scan = Some(Scan {
        rx,
        cancelled: Default::default(),
    });
    tx.send(Update::Done(Some(songs.into()), 0)).unwrap();
}
#[test]
fn filter_survives_completed_scan() {
    let mut a = fixture();
    a.search_query = "z".into();
    a.apply_filter();
    let songs = a.songs.clone();
    fake_result(&mut a, songs);
    a.poll_scan();
    assert_eq!(a.filtered_indices, [0])
}
#[test]
fn older_scan_cannot_overwrite_another_library() {
    let root = tempfile::tempdir().unwrap();
    let mut a = fixture();
    a.config.music_folder = "/fake".into();
    fake_result(&mut a, vec![song("A1")].into());
    let token = a.scan.as_ref().unwrap().cancelled.clone();
    a.switch(root.path().to_str().unwrap()).unwrap();
    assert!(token.load(std::sync::atomic::Ordering::Acquire));
    for _ in 0..200 {
        a.poll_scan();
        if a.scan.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5))
    }
    assert!(a.songs.is_empty() && a.scan.is_none());
    assert!(!cache_path(&a.config.music_folder).exists())
}
fn timings(mut f: impl FnMut()) -> (u128, u128) {
    for _ in 0..3 {
        f();
    }
    let mut ns: Vec<_> = (0..31)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_micros()
        })
        .collect();
    ns.sort_unstable();
    (ns[15], ns[29])
}

#[test]
#[ignore = "release microbenchmark"]
fn bench_filter_and_sort() {
    for n in [1000, 10000, 50000] {
        let mut a = App::default();
        a.songs = (0..n)
            .map(|i: usize| {
                let id = (i * 7919) % n;
                let prefix = match id % 10 {
                    0 => "夜風",
                    1..=4 => "夜空",
                    _ => "Sunset",
                };
                let mut s = song(&format!("{prefix} Track {id:06}"));
                s.artist = format!("歌手 Artist {}", id % 397);
                s
            })
            .collect::<Vec<_>>()
            .into();
        let (med, p95) = timings(|| {
            a.filtered_indices = (0..a.songs.len()).collect();
            a.sort_songs();
            black_box(&a.filtered_indices);
        });
        println!("SAMPLE {n} sort {n} {med} {p95}");
        for q in ["Track", "夜", "夜風", "Zzz"] {
            a.search_query = q.to_string();
            let (med, p95) = timings(|| {
                a.apply_filter();
                black_box(&a.filtered_indices);
            });
            println!("SAMPLE {n} {q} {} {med} {p95}", a.filtered_indices.len());
        }
    }
}

#[test]
fn singleton_and_mixed_text_match_reference() {
    let mut a = App::default();
    for n in [0, 1, 77] {
        a.songs = (0..n)
            .map(|i| {
                let names = [
                    "夜風",
                    "Kelvin",
                    "Ирина",
                    "あした",
                    "Zzz",
                    "İstanbul",
                    "OΣ",
                    "🌊e\u{301}",
                ];
                let mut s = song(names[i % names.len()]);
                s.artist = names[(i + 3) % names.len()].into();
                s
            })
            .collect::<Vec<_>>()
            .into();
        for mode in [
            SortMode::Album,
            SortMode::Folder,
            SortMode::Title,
            SortMode::Artist,
        ] {
            a.sort_mode = mode;
            a.search_query.clear();
            a.filtered_indices = (0..a.songs.len()).collect();
            a.sort_songs();
            let order = a.filtered_indices.clone();
            for q in [
                "夜風", "k", "あ", "イ", "り", "И", "zz", "i", "ς", "🌊", "e\u{301}", "missing", "",
            ] {
                a.search_query = q.into();
                let query = q.to_lowercase();
                let expected: Vec<_> = order
                    .iter()
                    .copied()
                    .filter(|&i| {
                        let s = &a.songs[i];
                        s.title.to_lowercase().contains(&query)
                            || s.artist.to_lowercase().contains(&query)
                    })
                    .collect();
                a.apply_filter();
                assert_eq!(a.filtered_indices, expected, "{mode:?} {q} {n}");
            }
        }
    }
}

fn playing(id: usize) -> App {
    let mut a = fixture();
    a.current = Some(id);
    a.duration = a.songs[id].duration;
    a.state = State::Paused;
    a.sync_queue();
    a
}
fn settle(a: &mut App) {
    let req = a.pending.take().unwrap();
    a.audio.invalidate();
    a.commit_request(req, 44100, None);
}
#[test]
fn queue_survives_search_sort_and_rescan() {
    let mut a = playing(2);
    input(&mut a, KeyCode::Char('/'));
    a.paste("no such song");
    assert_eq!(a.filtered_indices.len(), 0);
    assert_eq!(a.upcoming(true), Some(1));
    input(&mut a, KeyCode::Tab);
    a.sort(SortMode::Artist);
    a.install_library(
        vec![song("Bee"), song("Zoo"), song("Alpha"), song("Abc")].into(),
        true,
    );
    assert_eq!(a.queue, [2, 0, 1, 3]);
    assert_eq!(a.current, Some(2));
    assert_eq!(a.upcoming(true), Some(0));
    a.locate();
    assert_eq!(a.selected(), Some(2));
    assert_eq!(a.view, View::Queue);
    assert_eq!(a.search_query, "no such song");
}
#[test]
fn results_replace_only_on_success() {
    let mut a = playing(2);
    a.search_query = "be".into();
    a.apply_filter();
    a.use_results();
    assert_eq!(a.queue, [2, 1, 0]);
    a.cancel_request();
    assert!(!a.limited);
    a.use_results();
    settle(&mut a);
    assert!(a.limited);
    assert_eq!(a.queue, [1]);
    assert_eq!(a.current, Some(1));
    assert_eq!(a.view, View::Queue);
    a.pos = Duration::from_secs(77);
    a.reset_queue();
    assert_eq!(a.queue, [2, 1, 0]);
    assert_eq!(a.pos.as_secs(), 77);
}
#[test]
fn insertion_and_shuffle_history() {
    let mut a = playing(2);
    a.play_mode = PlayMode::Shuffle;
    for _ in 0..100 {
        a.sync_queue();
        assert_ne!(a.upcoming(true), a.current)
    }
    a.insert_next(0);
    assert_eq!(a.upcoming(true), Some(0));
    assert_eq!(a.queue, [2, 0, 1]);
    a.next(false);
    settle(&mut a);
    assert_eq!(a.history, [2]);
    assert_eq!(a.current, Some(0));
    a.previous();
    settle(&mut a);
    assert_eq!(a.current, Some(2));
    assert!(a.history.is_empty());
}
#[test]
fn loop_mode_and_rapid_next() {
    let mut a = playing(2);
    a.play_mode = PlayMode::Single;
    assert_eq!(a.upcoming(true), Some(2));
    assert_eq!(a.upcoming(false), Some(1));
    a.next(false);
    a.next(false);
    assert_eq!(a.pending.as_ref().unwrap().id, 0);
    settle(&mut a);
    a.play_mode = PlayMode::All;
    assert_eq!(a.upcoming(true), Some(2));
}
#[test]
fn invalid_switch_preserves_playback_and_library() {
    let mut a = playing(1);
    let root = tempfile::tempdir().unwrap();
    assert!(a
        .switch(root.path().join("absent").to_str().unwrap())
        .is_err());
    assert_eq!(a.current, Some(1));
    assert_eq!(a.queue, [2, 1, 0]);
    assert_eq!(a.state, State::Paused)
}
#[test]
fn repeated_seek_uses_preview_then_commits_once() {
    let mut a = playing(2);
    for _ in 0..3 {
        input(&mut a, KeyCode::Char('l'))
    }
    assert_eq!(a.pos, Duration::ZERO);
    assert_eq!(a.shown_pos().as_secs(), 15);
    a.apply_seek();
    assert_eq!(a.pos.as_secs(), 15);
    assert!(a.pending.is_none());
    assert_eq!(a.state, State::Paused);
    a.action(Action::Cue(Duration::from_secs(60)));
    assert_eq!(a.pos.as_secs(), 60);
    assert_eq!(a.state, State::Paused);
}
#[test]
fn search_input_cjk_and_combining_marks() {
    let mut a = fixture();
    a.install_library(vec![song("冬日暖阳"), song("晴空")].into(), true);
    a.action(Action::Search);
    a.paste("DRNY");
    assert_eq!(a.filtered_indices, [0]);
    a.config.pinyin = false;
    a.apply_filter();
    assert!(a.filtered_indices.is_empty());
    a.search_query.clear();
    a.search_cursor = 0;
    a.paste("晴e\u{301}空");
    input(&mut a, KeyCode::Left);
    input(&mut a, KeyCode::Backspace);
    assert_eq!(a.search_query, "晴空");
    assert_eq!(a.filtered_indices, [1])
}
#[test]
fn failed_open_keeps_current_song() {
    let mut a = playing(1);
    a.request(0, Duration::ZERO, Intent::Pick);
    for _ in 0..200 {
        a.poll_audio();
        if a.pending.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(a.message.contains("播放失败"));
    assert_eq!(a.current, Some(1));
    assert_eq!(a.state, State::Paused)
}
#[test]
fn restored_track_is_paused_and_uses_saved_position() {
    let mut a = App::default();
    a.config.last_song_path = song("Bee").path;
    a.config.last_position_secs = 98;
    a.restore = true;
    a.install_library(vec![song("Foo"), song("Bee")].into(), true);
    assert_eq!(a.state, State::Paused);
    assert_eq!(a.current, Some(1));
    assert_eq!(a.pos.as_secs(), 98);
    a.state = State::Ended;
    a.snapshot();
    assert_eq!(a.config.last_position_secs, 0)
}
#[test]
fn mouse_seek_volume_and_modal_isolation() {
    use crossterm::event::{MouseButton as B, MouseEvent, MouseEventKind as M};
    let mut a = playing(1);
    let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
    t.draw(|f| Ui::render(f, &mut a)).unwrap();
    for act in [Action::Seek, Action::Volume] {
        let (r, _) = *a.hits.iter().find(|(_, s)| *s == act).unwrap();
        for (kind, dx) in [
            (M::Down(B::Left), 0),
            (M::Drag(B::Left), r.width - 1),
            (M::Up(B::Left), r.width / 2),
        ] {
            a.mouse_event(MouseEvent {
                kind,
                column: r.x + dx,
                row: r.y,
                modifiers: KeyModifiers::NONE,
            });
        }
    }
    assert!((99..=101).contains(&a.pos.as_secs()));
    assert_eq!(a.volume, 50);
    a.action(Action::Help);
    t.draw(|f| Ui::render(f, &mut a)).unwrap();
    assert!(a.hits.iter().all(|(_, s)| *s == Action::Back));
}
#[test]
fn render_all_layouts_and_hostile_tags() {
    let mut a = playing(1);
    Arc::make_mut(&mut a.songs)[1].title = "开头\u{1b}[31m文字\n👩‍💻".repeat(30);
    a.details.lyrics.lyrics =
        crate::lyrics::parse_lrc("[00:00.00]歌词\n[00:00.00]翻译\n[00:02.50]<00:02.50>文字");
    a.search_query = "长字符串".repeat(50);
    a.search_cursor = a.search_query.len();
    for (w, h) in [
        (1, 1),
        (40, 10),
        (36, 12),
        (44, 16),
        (58, 20),
        (70, 20),
        (80, 24),
        (107, 25),
        (108, 24),
        (120, 30),
        (160, 45),
    ] {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        for v in View::TABS {
            for m in [
                Mode::Normal,
                Mode::Help,
                Mode::Cover,
                Mode::Theme,
                Mode::Custom,
                Mode::Library,
                Mode::Path,
                Mode::Confirm,
                Mode::Search,
            ] {
                a.view = v;
                a.mode = m;
                t.draw(|f| Ui::render(f, &mut a)).unwrap();
                assert!(t
                    .backend()
                    .buffer()
                    .content
                    .iter()
                    .all(|c| !c.symbol().chars().any(char::is_control)));
                assert!(a
                    .hits
                    .iter()
                    .all(|(r, _)| r.right() <= w && r.bottom() <= h))
            }
        }
    }
}
#[test]
fn cover_and_external_bilingual_lyrics() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("音频.flac");
    std::fs::write(path.with_extension("lrc"), "[00:01.00]主行\n[00:01.00]译文").unwrap();
    image::RgbImage::from_pixel(10, 20, image::Rgb([21, 170, 45]))
        .save(root.path().join("cover.png"))
        .unwrap();
    let d = Details::load(path.to_str().unwrap(), "", true);
    assert!(d.art.is_some());
    assert_eq!(d.lyrics.lyrics.len(), 1);
    assert!(Details::load(path.to_str().unwrap(), "", false)
        .art
        .is_none())
}

#[test]
fn next_skips_a_failed_candidate_without_replacing_the_current_track() {
    let mut a = playing(2);
    a.insert_next(1);
    a.next(false);
    for _ in 0..200 {
        a.poll_audio();
        if a.pending.is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5))
    }
    assert!(a.pending.is_none());
    assert_eq!(a.current, Some(2));
    assert_eq!(a.upcoming(false), Some(0));
}
#[test]
fn pinyin_index_survives_resort_and_field_changes() {
    let mut a = App::default();
    let mut s = song("薄暮海岸");
    s.artist = "山水".into();
    a.install_library(vec![s, song("白天")].into(), true);
    a.search_query = "bmha".into();
    a.apply_filter();
    assert_eq!(a.filtered_indices, [0]);
    a.sort(SortMode::Album);
    assert_eq!(a.filtered_indices, [0]);
    a.search_mode = SearchMode::Artist;
    a.apply_filter();
    assert!(a.filtered_indices.is_empty());
    a.search_query = "ss".into();
    a.apply_filter();
    assert_eq!(a.filtered_indices, [0])
}
#[test]
fn tiny_screen_keeps_controls_and_selection() {
    let mut a = playing(1);
    let mut t = Terminal::new(TestBackend::new(40, 10)).unwrap();
    t.draw(|f| Ui::render(f, &mut a)).unwrap();
    assert!(a.playlist_visible_height > 0);
    assert!(a.hits.iter().any(|(_, action)| *action == Action::Toggle));
    input(&mut a, KeyCode::Char('2'));
    input(&mut a, KeyCode::Enter);
    assert_eq!(a.pending.as_ref().unwrap().id, 1);
}
#[test]
fn keyboard_lyrics_and_interrupted_drag() {
    let mut a = playing(1);
    a.view = View::Lyrics;
    a.details.lyrics.lyrics = crate::lyrics::parse_lrc("[00:02.00]第一句\n[00:06.00]第二句");
    input(&mut a, KeyCode::Down);
    input(&mut a, KeyCode::Down);
    assert_eq!(a.shown_pos().as_secs(), 6);
    input(&mut a, KeyCode::Up);
    assert_eq!(a.shown_pos().as_secs(), 2);
    a.apply_seek();
    a.drag = Some((Rect::new(0, 0, 40, 1), Action::Seek));
    a.preview_seek(Duration::from_secs(30), false);
    a.cancel_drag();
    assert!(a.preview.is_none());
    assert_eq!(a.pos.as_secs(), 2);
    assert_eq!(a.state, State::Paused)
}

fn lyric_app(lrc: &str) -> App {
    let mut a = playing(1);
    a.state = State::Playing;
    a.view = View::Lyrics;
    a.width = 74;
    a.height = 28;
    a.details.lyrics.lyrics = crate::lyrics::parse_lrc(lrc);
    a
}
#[test]
fn lyrics_fade_across_each_boundary_and_sweep_once() {
    let a = lyric_app("[00:01.00]青绿色的灯\n[00:06.00]海岸线\n[00:20.00]没有下一条");
    let sample = |ms| a.lyric_motion(Duration::from_millis(ms));
    assert_eq!(sample(0), LyricMotion::default());
    assert!(sample(1000).shift < sample(1160).shift);
    assert!(sample(1160).shift < sample(1300).shift);
    assert!(sample(2200).shine.unwrap() < sample(3700).shine.unwrap());
    assert!(sample(5700).shift < sample(5860).shift);
    assert_eq!(sample(5999).shift, -sample(6000).shift);
    assert_eq!(sample(14500), LyricMotion::default());
    assert!(sample(21350).shine.is_some());
    assert_eq!(sample(46000), LyricMotion::default());
}
#[test]
fn effects_ignore_pause_modal_hidden_or_seek_preview() {
    let mut a = lyric_app("[00:00.00]微光沿着海面移动\n[00:04.00]远处");
    let at = Duration::from_secs(2);
    assert!(a.lyric_motion(at).shine.is_some());
    a.state = State::Paused;
    assert_eq!(a.lyric_motion(at), LyricMotion::default());
    a.state = State::Playing;
    a.mode = Mode::Help;
    assert_eq!(a.lyric_motion(at), LyricMotion::default());
    a.mode = Mode::Normal;
    a.preview = Some(at);
    assert_eq!(a.lyric_motion(at), LyricMotion::default());
    a.preview = None;
    a.view = View::Library;
    a.height = 16;
    assert_eq!(a.lyric_motion(at), LyricMotion::default());
    a.view = View::Lyrics;
    assert!(a.lyric_motion(at).shine.is_some());
    a.no_color = true;
    assert_eq!(a.lyric_motion(at), LyricMotion::default());
}
#[test]
fn effects_switch_roundtrips_and_old_configuration_works() {
    let mut a = lyric_app("[00:00.00]任意歌词\n[00:05.00]下一行");
    let cfg: Config = toml::from_str("volume = 71").unwrap();
    assert_eq!(cfg.lyric_effects, LyricEffects::Full);
    input(&mut a, KeyCode::Char('e'));
    assert_eq!(a.config.lyric_effects, LyricEffects::Fade);
    assert_eq!(a.lyric_motion(Duration::from_secs(2)).shine, None);
    assert_ne!(a.lyric_motion(Duration::from_millis(120)).shift, 0);
    input(&mut a, KeyCode::Char('E'));
    assert_eq!(
        a.lyric_motion(Duration::from_millis(120)),
        LyricMotion::default()
    );
    let cfg: Config = toml::from_str(&toml::to_string(&a.config).unwrap()).unwrap();
    assert_eq!(cfg.lyric_effects, LyricEffects::Off);
    a.action(Action::Effects);
    assert_eq!(a.config.lyric_effects, LyricEffects::Full);
    a.action(Action::Search);
    input(&mut a, KeyCode::Char('e'));
    assert_eq!(a.search_query, "e");
    assert_eq!(a.config.lyric_effects, LyricEffects::Full)
}
#[test]
fn word_timing_and_translation_work_in_either_order() {
    let src = "[00:00.00]<00:00.00>青い<00:01.00>海";
    let sub = "[00:00.00]蓝色的海";
    for s in [
        format!("{src}\n{sub}"),
        format!("{sub}\n{src}"),
        format!("{src} / 蓝色的海"),
    ] {
        let a = lyric_app(&s);
        let lm = &a.details.lyrics;
        assert_eq!(
            lm.current(Duration::ZERO).unwrap().translation(),
            Some("蓝色的海")
        );
        for (ms, n) in [(500, 1), (1000, 2), (2000, 2)] {
            let p = Duration::from_millis(ms);
            assert_eq!(lm.cue(p).1, n);
            assert_eq!(a.lyric_motion(p).shine, None)
        }
    }
}
#[test]
fn empty_and_very_short_lines_do_not_flash_or_divide_by_zero() {
    let a = lyric_app("[00:00.00]短句\n[00:00.03]快速\n[00:00.06]\n[00:12.00]结束");
    for ms in [0, 15, 30, 59, 500, 1000, 5000, 10000] {
        assert_eq!(
            a.lyric_motion(Duration::from_millis(ms)),
            LyricMotion::default()
        )
    }
}
#[test]
fn depth_fades_translation_with_primary_and_preserves_clicks() {
    use ratatui::style::Color;
    let mut a=lyric_app("[00:00.00]甲行 / 壹行\n[00:03.00]乙行 / 贰行\n[00:06.00]丙行 / 叁行\n[00:09.00]丁行 / 肆行\n[00:12.00]戊行 / 伍行");
    a.config.lyric_effects = LyricEffects::Fade;
    let mut term = Terminal::new(TestBackend::new(74, 28)).unwrap();
    let mut sample = |t| {
        a.pos = Duration::from_millis(t);
        term.draw(|f| Ui::render(f, &mut a)).unwrap();
        let buf = term.backend().buffer();
        let light = |s: &str| {
            let idx = buf.content.iter().position(|c| c.symbol() == s).unwrap();
            let Color::Rgb(r, g, b) = buf.content[idx].fg else {
                panic!()
            };
            if s == "叁" || s == "丙" {
                let (x, y) = buf.pos_of(idx);
                assert!(a
                    .hits
                    .iter()
                    .any(|(r, act)| *act == Action::Cue(Duration::from_secs(6))
                        && r.contains((x, y).into())))
            }
            r as usize + g as usize + b as usize
        };
        (light("甲"), light("乙"), light("丙"), light("叁"))
    };
    let mid = sample(7500);
    let edge = sample(6000);
    let before = sample(5999);
    assert!(mid.0 < mid.1 && mid.1 < mid.2 && mid.2 > mid.3);
    assert!(mid.2 > edge.2 && mid.3 > edge.3);
    assert_eq!((edge.2, edge.3), (before.2, before.3))
}
#[test]
fn sweep_keeps_graphemes_and_moves_left_to_right() {
    use ratatui::style::Color;
    let mut a = lyric_app("[00:00.00]海岸の光 e\u{301} 雲の隙間に月が見える\n[00:05.00]余白");
    let mut term = Terminal::new(TestBackend::new(74, 28)).unwrap();
    let mut sample = |t| {
        a.pos = Duration::from_millis(t);
        term.draw(|f| Ui::render(f, &mut a)).unwrap();
        let buf = term.backend().buffer();
        let y = buf
            .pos_of(buf.content.iter().position(|c| c.symbol() == "海").unwrap())
            .1;
        let text: String = (0..74).map(|x| buf[(x, y)].symbol()).collect();
        let bright = (0..74)
            .max_by_key(|x| match buf[(*x, y)].fg {
                Color::Rgb(r, _, _) if buf[(*x, y)].symbol() != " " => r,
                _ => 0,
            })
            .unwrap();
        (text, bright)
    };
    let (left, first) = sample(1800);
    let (right, last) = sample(3250);
    assert_eq!(left, right);
    assert!(left.contains("e\u{301}"));
    assert!(last > first + 5)
}

/// Validate the same terminal frames used by the player, without a sound device.
/// An optional export target must be a new path, so prior work is never replaced.
#[test]
fn full_lyric_view_playback_frames() {
    use ratatui::style::{Color, Modifier};
    use std::io::Write;
    let mut a = lyric_app(concat!(
        "[00:00.00]最後の船が港を出る / 最后一班船离开码头\n",
        "[00:03.00]遠い窓に灯りがともる / 远处的窗亮起了灯\n",
        "[00:06.00]光の帯が海を渡っていく / 一道微光缓缓掠过海面\n",
        "[00:09.00]風が古い地図をめくる / 风吹开了旧地图\n",
        "[00:12.00]小さな島が顔を出す / 纸上露出一座小岛\n",
        "[00:15.00]夕暮れの色を覚えている / 还记得黄昏的颜色\n",
        "[00:18.00]ここで少し休もう / 就在这里歇一会儿\n",
    ));
    let s = &mut Arc::make_mut(&mut a.songs)[1];
    s.title = "岛屿来信".to_owned();
    s.artist = "青潭".to_owned();
    s.album = "暮色航线".to_owned();
    a.duration = Duration::from_secs(233);
    a.volume = 80;
    let mut term = Terminal::new(TestBackend::new(72, 28)).unwrap();
    let mut file = std::env::var_os("RPLAYER_EXPORT_TEST_FRAMES")
        .map(|p| std::io::BufWriter::new(std::fs::File::create_new(p).unwrap()));
    let rgb = |color: Color| match color {
        Color::Rgb(r, g, b) => ((r as u32) << 16) + ((g as u32) << 8) + b as u32,
        _ => 0,
    };
    for frame in 0..225 {
        a.pos = Duration::from_millis(6000 + frame * 40);
        term.draw(|f| Ui::render(f, &mut a)).unwrap();
        assert!(a.hits.iter().any(|(_, act)| *act == Action::Effects));
        assert!(
            a.hits
                .iter()
                .filter(|(_, act)| matches!(act, Action::Cue(_)))
                .count()
                >= 8
        );
        if let Some(file) = &mut file {
            let buf = term.backend().buffer();
            let cells: Vec<_> = buf
                .content
                .iter()
                .map(|c| {
                    (
                        c.symbol(),
                        rgb(c.fg),
                        rgb(c.bg),
                        c.modifier.contains(Modifier::BOLD),
                    )
                })
                .collect();
            serde_json::to_writer(&mut *file, &cells).unwrap();
            writeln!(file).unwrap();
        }
    }
    if let Some(file) = &mut file {
        file.flush().unwrap()
    }
}

fn wheel(a: &mut App, down: bool, column: u16, row: u16) {
    use crossterm::event::{MouseEvent, MouseEventKind};
    a.mouse_event(MouseEvent {
        kind: if down {
            MouseEventKind::ScrollDown
        } else {
            MouseEventKind::ScrollUp
        },
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
}

#[test]
fn wheel_matches_list_direction_and_clamps_at_both_ends() {
    let mut a = App::default();
    a.install_library(
        (0..15)
            .map(|i| song(&format!("{i:02}")))
            .collect::<Vec<_>>()
            .into(),
        true,
    );
    for view in [View::Library, View::Queue] {
        a.set_view(view);
        a.playlist_visible_height = 5;
        a.focus(Some(4));
        wheel(&mut a, true, 8, 6);
        assert_eq!((a.selected_index, a.scroll_offset), (7, 3));
        wheel(&mut a, false, 8, 6);
        assert_eq!(a.selected_index, 4);
        for _ in 0..6 {
            wheel(&mut a, false, 8, 6)
        }
        assert_eq!((a.selected_index, a.scroll_offset), (0, 0));
        for _ in 0..6 {
            wheel(&mut a, true, 8, 6)
        }
        assert_eq!((a.selected_index, a.scroll_offset), (14, 10));
    }
    a.set_view(View::Library);
    a.action(Action::Search);
    a.paste("0");
    wheel(&mut a, true, 8, 6);
    assert_eq!(a.selected_index, 3);
    wheel(&mut a, false, 8, 6);
    assert_eq!(a.selected_index, 0);
}

#[test]
fn wheel_up_increases_volume_and_down_decreases_it() {
    let mut a = playing(1);
    let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
    t.draw(|f| Ui::render(f, &mut a)).unwrap();
    for action in [Action::Volume, Action::Mute] {
        let r = a.hits.iter().find(|(_, act)| *act == action).unwrap().0;
        for (value, down, expected) in [
            (80, false, 85),
            (85, true, 80),
            (2, true, 0),
            (198, false, 200),
        ] {
            a.set_volume(value);
            let old = a.selected_index;
            wheel(&mut a, down, r.x, r.y);
            assert_eq!(a.volume, expected);
            assert_eq!(a.selected_index, old);
        }
    }
}

#[test]
fn wheel_uses_modal_direction_and_never_changes_the_underlying_list() {
    let mut a = fixture();
    a.selected_index = 1;
    a.config.recent = vec![crate::config::Recent::default(); 3];
    for mode in [Mode::Help, Mode::Library, Mode::Theme] {
        a.mode = mode;
        a.modal_index = 1;
        wheel(&mut a, false, 12, 8);
        assert_eq!(a.modal_index, 0);
        wheel(&mut a, true, 12, 8);
        assert_eq!(a.modal_index, 1);
        assert_eq!(a.selected_index, 1)
    }
}

#[test]
fn wheel_never_seeks_and_only_text_is_clickable_in_all_lyric_views() {
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    for (v, mode, w, h) in [
        (View::Lyrics, Mode::Normal, 120, 30),
        (View::Library, Mode::Normal, 120, 30),
        (View::Queue, Mode::Normal, 80, 24),
        (View::Library, Mode::Focus, 120, 30),
        (View::Library, Mode::Focus, 44, 22),
    ] {
        let mut a = lyric_app("[00:01.00]一\n[00:03.00]主行 / 译行\n[00:05.00]三");
        a.set_view(v);
        a.mode = mode;
        a.pos = Duration::from_millis(3250);
        a.state = State::Paused;
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| Ui::render(f, &mut a)).unwrap();
        let old = a.selected();
        let lines: Vec<_> = a
            .hits
            .iter()
            .filter(|(_, k)| *k == Action::Cue(Duration::from_secs(3)))
            .map(|(r, _)| *r)
            .collect();
        assert_eq!(lines.len(), 2, "{v:?} {w} {h}");
        let click = |a: &mut App, x, y| {
            a.mouse_event(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: x,
                row: y,
                modifiers: KeyModifiers::NONE,
            })
        };
        for r in lines {
            a.pos = Duration::from_millis(3250);
            wheel(&mut a, false, r.x, r.y);
            wheel(&mut a, true, r.x, r.y);
            click(&mut a, r.right() + 2, r.y);
            assert_eq!(a.shown_pos(), Duration::from_millis(3250));
            assert_eq!(a.selected(), old);
            assert!(a.jump_at.is_none() && a.pending.is_none());
            click(&mut a, r.x, r.y);
            assert_eq!(a.pos, Duration::from_secs(3));
            assert_eq!(a.state, State::Paused);
        }
    }
}

#[test]
fn scrolling_from_whitespace_in_each_panel_keeps_bilingual_text_clickable() {
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    for (view, mode, w, h) in [
        (View::Lyrics, Mode::Normal, 120, 30),
        (View::Library, Mode::Normal, 120, 30),
        (View::Library, Mode::Search, 132, 36),
        (View::Favorites, Mode::Normal, 108, 24),
        (View::Queue, Mode::Normal, 80, 24),
        (View::Library, Mode::Focus, 120, 30),
        (View::Lyrics, Mode::Focus, 44, 22),
    ] {
        let mut a = lyric_app("[00:01]开始\n[00:03]原位置\n[00:04]\n[00:06]<00:06>新的<00:07>一行 / 新译文\n[00:09]最后");
        a.set_view(view);
        a.mode = mode;
        a.state = State::Paused;
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        let selected = a.selected();
        for translation in [false, true] {
            a.pos = Duration::from_millis(3456);
            term.draw(|f| Ui::render(f, &mut a)).unwrap();
            let area = a.lyric_area;
            assert!(!area.is_empty());
            let (x, y) = (area.right() - 1, area.bottom() - 1);
            assert!(!a.hits.iter().any(|(r, _)| r.contains((x, y).into())));
            wheel(&mut a, true, x, y);
            assert_eq!(a.lyric_browse.unwrap().anchor, Duration::from_secs(6));
            term.draw(|f| Ui::render(f, &mut a)).unwrap();
            let rows: Vec<_> = a
                .hits
                .iter()
                .filter(|(_, k)| *k == Action::Cue(Duration::from_secs(6)))
                .map(|(r, _)| *r)
                .collect();
            assert_eq!(rows.len(), 2, "{view:?} {mode:?} {w}x{h}");
            let click = |a: &mut App, x, y| {
                a.mouse_event(MouseEvent {
                    kind: MouseEventKind::Down(MouseButton::Left),
                    column: x,
                    row: y,
                    modifiers: KeyModifiers::NONE,
                })
            };
            click(&mut a, x, y);
            assert!(a.lyric_browse.is_some());
            assert_eq!(a.pos, Duration::from_millis(3456));
            assert_eq!(a.selected(), selected);
            assert!(a.pending.is_none() && a.jump_at.is_none() && a.preview.is_none());
            let target = rows[usize::from(translation)];
            click(&mut a, target.x, target.y);
            assert_eq!(a.shown_pos(), Duration::from_secs(6));
            assert_eq!(a.state, State::Paused);
            assert_eq!(a.mode, mode);
            assert!(a.lyric_browse.is_none());
        }
    }
}

#[test]
fn browsing_holds_every_cell_until_idle_then_follows_live_media_time() {
    let mut a = lyric_app("[00:00]开场 / intro\n[00:03]<00:03>甲<00:04>乙 / 译文\n[00:06]下一行\n[00:09]正在唱的这句\n[00:14]尾声");
    let mut term = Terminal::new(TestBackend::new(80, 31)).unwrap();
    a.pos = Duration::from_millis(1200);
    assert!(a.lyric_motion(a.pos).shine.is_some());
    term.draw(|f| Ui::render(f, &mut a)).unwrap();
    let area = a.lyric_area;
    let now = Instant::now();
    a.browse_lyrics(true, now);
    let snap = |term: &Terminal<TestBackend>| {
        area.positions()
            .map(|p| term.backend().buffer()[p].clone())
            .collect::<Vec<_>>()
    };
    term.draw(|f| Ui::render(f, &mut a)).unwrap();
    let still = snap(&term);
    let cell = |s: &str| still.iter().find(|c| c.symbol() == s).unwrap();
    assert_eq!(cell("甲").fg, cell("乙").fg);
    assert_ne!(cell("甲").fg, cell("译").fg);
    for ms in [2990, 3000, 3750, 4001, 6100, 10400] {
        a.pos = Duration::from_millis(ms);
        assert_eq!(a.lyric_motion(a.pos), LyricMotion::default());
        assert_eq!(a.playback_poll_delay(), Duration::from_millis(115));
        term.draw(|f| Ui::render(f, &mut a)).unwrap();
        assert_eq!(snap(&term), still);
    }
    a.dirty = false;
    a.expire_lyric_browse(now + Duration::from_millis(4999));
    assert!(!a.dirty && a.lyric_browse.is_some());
    a.expire_lyric_browse(now + Duration::from_secs(5));
    assert!(a.dirty && a.lyric_browse.is_none());
    assert_eq!(a.shown_pos(), Duration::from_millis(10400));
    assert!(a.lyric_motion(a.pos).shine.is_some());
    term.draw(|f| Ui::render(f, &mut a)).unwrap();
    assert_ne!(snap(&term), still);
    assert!(snap(&term)
        .iter()
        .any(|c| c.symbol() == "正" && c.modifier.contains(ratatui::style::Modifier::BOLD)));
}

#[test]
fn every_notch_renews_browse_timeout_even_at_an_edge_while_paused() {
    let mut a = lyric_app("[00:02]一\n[00:03]\n[00:05]二 / two\n[00:08]三\n[00:11]");
    a.state = State::Paused;
    a.pos = Duration::from_secs(5);
    let start = Instant::now();
    for (second, down, want) in [
        (0, false, 2),
        (4, false, 2),
        (8, true, 5),
        (9, true, 8),
        (10, true, 8),
        (11, false, 5),
    ] {
        let now = start + Duration::from_secs(second);
        a.browse_lyrics(down, now);
        let b = a.lyric_browse.unwrap();
        assert_eq!(b.anchor, Duration::from_secs(want));
        assert_eq!(b.until, now + Duration::from_secs(5));
        assert_eq!(a.pos, Duration::from_secs(5));
    }
    a.expire_lyric_browse(start + Duration::from_secs(15));
    assert!(a.lyric_browse.is_some());
    a.expire_lyric_browse(start + Duration::from_secs(16));
    assert!(a.lyric_browse.is_none());
    assert_eq!(a.state, State::Paused);
    assert_eq!(a.pos, Duration::from_secs(5));
}

#[test]
fn lyric_wheel_does_not_leak_through_overlays_or_compete_with_list_and_volume() {
    let mut a = lyric_app("[00:00]一\n[00:02]二");
    a.set_view(View::Queue);
    let mut term = Terminal::new(TestBackend::new(130, 34)).unwrap();
    term.draw(|f| Ui::render(f, &mut a)).unwrap();
    let (x, y) = (a.lyric_area.x + 4, a.lyric_area.y);
    let art = a.hits.iter().find(|(_, k)| *k == Action::Cover).unwrap().0;
    let old = a.selected();
    wheel(&mut a, true, art.x, art.y);
    assert_eq!(a.selected(), old);
    assert!(a.lyric_browse.is_none());
    a.action(Action::Help);
    term.draw(|f| Ui::render(f, &mut a)).unwrap();
    wheel(&mut a, true, x, y);
    assert_eq!(a.modal_index, 1);
    assert!(a.lyric_browse.is_none());
    a.action(Action::Back);
    term.draw(|f| Ui::render(f, &mut a)).unwrap();
    wheel(&mut a, true, x, y);
    let until = a.lyric_browse.unwrap().until;
    let volume = a.hits.iter().find(|(_, k)| *k == Action::Volume).unwrap().0;
    a.volume = 50;
    wheel(&mut a, true, volume.x, volume.y);
    assert_eq!(a.volume, 45);
    let list = a.song_rows;
    wheel(&mut a, true, list.x + 1, list.y);
    assert_ne!(a.selected(), old);
    assert_eq!(a.lyric_browse.unwrap().until, until);
    a.action(Action::Sidebar);
    term.draw(|f| Ui::render(f, &mut a)).unwrap();
    assert!(a.lyric_area.is_empty() && a.lyric_browse.is_none());
    a.action(Action::Sidebar);
    a.details.lyrics = Default::default();
    term.draw(|f| Ui::render(f, &mut a)).unwrap();
    assert!(a.lyric_area.is_empty());
    wheel(&mut a, true, x, y);
    assert!(a.lyric_browse.is_none());
}

#[test]
fn user_seeks_and_track_changes_leave_reading_without_changing_effect_preference() {
    for effect in [LyricEffects::Full, LyricEffects::Fade, LyricEffects::Off] {
        let mut a = lyric_app("[00:00]开场\n[00:02]下一行\n[00:05]结束");
        a.config.lyric_effects = effect;
        a.state = State::Paused;
        a.browse_lyrics(true, Instant::now());
        input(&mut a, KeyCode::Down);
        assert!(a.lyric_browse.is_none());
        assert_eq!(a.shown_pos(), Duration::from_secs(2));
        a.apply_seek();
        a.browse_lyrics(true, Instant::now());
        let epoch = a.media_epoch;
        media::handle(
            &mut a,
            media::Command::Seek {
                epoch,
                at: Duration::from_millis(1200),
            },
        );
        assert!(a.lyric_browse.is_none());
        assert_eq!(a.pos, Duration::from_millis(1200));
        a.browse_lyrics(true, Instant::now());
        a.preview_seek(Duration::from_secs(4), false);
        assert!(a.lyric_browse.is_none());
        a.browse_lyrics(false, Instant::now());
        assert!(a.lyric_browse.is_none());
        a.apply_seek();
        a.browse_lyrics(false, Instant::now());
        assert!(a.lyric_browse.is_some());
        a.next(false);
        settle(&mut a);
        assert!(a.lyric_browse.is_none());
        assert_eq!(a.config.lyric_effects, effect);
        assert_eq!(a.current, Some(0));
    }
}

#[test]
fn blank_timestamps_remain_timed_but_are_skipped_in_manual_reading() {
    let a = lyric_app("[00:01]\n[00:02]甲\n[00:03]\n[00:04]乙\n[00:05]");
    let lm = &a.details.lyrics;
    let s = Duration::from_secs;
    for (from, down, to) in [
        (0, true, 2),
        (1, false, 2),
        (2, false, 2),
        (2, true, 4),
        (3, false, 2),
        (3, true, 4),
        (4, true, 4),
        (5, true, 4),
        (10, false, 4),
    ] {
        assert_eq!(lm.browse_step(s(from), down), Some(s(to)));
    }
    assert_eq!(lm.around(s(3), 6, false).len(), 5);
    assert_eq!(lm.around(s(2), 6, true).len(), 2);
    let mut empty = lyric_app("[00:00]\n[00:10]");
    empty.browse_lyrics(true, Instant::now());
    assert!(empty.lyric_browse.is_none());
    let mut one = lyric_app("[00:03]只有一句");
    one.browse_lyrics(true, Instant::now());
    assert_eq!(one.lyric_browse.unwrap().anchor, s(3));
}

#[test]
fn single_play_indicator_remains_distinct_from_list_focus() {
    let mut a = playing(1);
    a.state = State::Playing;
    for view in [View::Library, View::Queue] {
        for w in [40, 80, 132] {
            let mut t = Terminal::new(TestBackend::new(w, 30)).unwrap();
            a.set_view(view);
            for selected in [1, 2] {
                a.selected_index = selected;
                a.adjust_scroll();
                t.draw(|f| Ui::render(f, &mut a)).unwrap();
                let buf = t.backend().buffer();
                let y = a.song_rows.y + 1;
                let marker = if w < 60 { 2 } else { 3 };
                let title = if w < 60 { 5 } else { 8 };
                assert_eq!(buf[(marker, y)].symbol(), "▶");
                assert_eq!(buf[(1, y)].symbol(), " ");
                assert_eq!(buf[(title, y)].symbol(), "B");
                assert_eq!(buf[(marker, y)].fg, buf[(title, y)].fg);
                assert_eq!(buf[(title, y)].bg != buf[(title, y - 1)].bg, selected == 1);
                assert!((marker + 1..title).all(|x| buf[(x, y)].symbol() == " "));
                assert_eq!(buf[(title, y + 1)].symbol(), "Z");
            }
        }
    }
    a.no_color = true;
    a.selected_index = 2;
    let mut t = Terminal::new(TestBackend::new(80, 24)).unwrap();
    t.draw(|f| Ui::render(f, &mut a)).unwrap();
    assert_eq!(t.backend().buffer()[(1, a.song_rows.y + 2)].symbol(), "›");
}

#[test]
fn cover_zoom_keeps_the_current_view_focus_and_playback() {
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    let mut a = playing(1);
    a.details.art = Some(image::RgbImage::from_pixel(72, 72, image::Rgb([46, 132, 111])).into());
    let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
    for view in [View::Library, View::Queue, View::Lyrics] {
        a.set_view(view);
        let focus = a.selected_index;
        t.draw(|f| Ui::render(f, &mut a)).unwrap();
        let hit = a
            .hits
            .iter()
            .find(|(r, act)| *act == Action::Cover && r.height > 1)
            .unwrap()
            .0;
        a.mouse_event(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: hit.x + hit.width / 2,
            row: hit.y + hit.height / 2,
            modifiers: KeyModifiers::NONE,
        });
        assert_eq!(a.mode, Mode::Cover);
        t.draw(|f| Ui::render(f, &mut a)).unwrap();
        let buf = t.backend().buffer();
        assert_eq!(
            buf.content
                .iter()
                .filter(|c| c.bg == ratatui::style::Color::Rgb(46, 132, 111))
                .count(),
            56 * 28
        );
        // Only the full-screen return area and current-track star may receive clicks.
        assert_eq!(a.hits.len(), 2);
        assert_eq!(a.hits[0], (Rect::new(0, 0, 120, 30), Action::Back));
        assert_eq!(a.hits[1], (Rect::new(1, 0, 3, 1), Action::Favorite(1)));
        wheel(&mut a, true, 3, 9);
        assert_eq!(a.selected_index, focus);
        input(&mut a, KeyCode::Esc);
        assert_eq!(
            (a.view, a.mode, a.current, a.state),
            (view, Mode::Normal, Some(1), State::Paused)
        );
        input(&mut a, KeyCode::Char('z'));
        assert_eq!(a.mode, Mode::Cover);
        input(&mut a, KeyCode::Char('Z'));
        assert_eq!(a.mode, Mode::Normal);
    }
    input(&mut a, KeyCode::Char('/'));
    input(&mut a, KeyCode::Char('z'));
    assert_eq!(a.mode, Mode::Search);
    assert_eq!(a.search_query, "z");
}

#[test]
fn cover_leaves_room_for_both_lyric_lines_and_queue() {
    let mut a = lyric_app("[00:00.00]原文 / 译文\n[00:03.00]丙行 / 丁行");
    a.view = View::Library;
    for (w, h) in [(108, 24), (119, 26), (120, 30), (132, 34), (160, 45)] {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        for (x, y) in [(50, 50), (48, 100), (100, 48)] {
            a.details = Details {
                lyrics: std::mem::take(&mut a.details.lyrics),
                art: Some(image::RgbImage::new(x, y).into()),
                rendered: None,
            };
            t.draw(|f| Ui::render(f, &mut a)).unwrap();
            let buf = t.backend().buffer();
            for label in ["原", "译", "下"] {
                assert!(
                    buf.content.iter().any(|c| c.symbol() == label),
                    "{w}x{h} {label}"
                );
            }
            assert!(
                a.hits
                    .iter()
                    .filter(|(_, act)| *act == Action::Cue(Duration::ZERO))
                    .count()
                    >= 2
            );
            if (w, h, x, y) == (120, 30, 50, 50) {
                assert_eq!(
                    buf.content
                        .iter()
                        .filter(|c| c.bg == ratatui::style::Color::Rgb(0, 0, 0))
                        .count(),
                    26 * 13
                );
            }
        }
    }
}

#[test]
fn cover_config_and_source_resolution_preserve_small_images() {
    let cfg: Config = toml::from_str("cover = true").unwrap();
    assert!(cfg.cover_quadrants);
    let cfg: Config = toml::from_str("cover_quadrants = false").unwrap();
    assert!(!cfg.cover_quadrants);
    let root = tempfile::tempdir().unwrap();
    let p = root.path().join("track.flac");
    image::RgbaImage::from_pixel(70, 36, image::Rgba([255, 0, 0, 0]))
        .save(p.with_extension("png"))
        .unwrap();
    let img = Details::load(p.to_str().unwrap(), "", true).art.unwrap();
    assert_eq!(img.dimensions(), (70, 36));
    assert_eq!(img.get_pixel(25, 15).0, [20, 30, 36]);
    image::RgbImage::new(1200, 600)
        .save(p.with_extension("jpg"))
        .unwrap();
    let img = Details::load(p.to_str().unwrap(), "", true).art.unwrap();
    assert_eq!(img.dimensions(), (512, 256));
    std::fs::write(p.with_extension("jpg"), b"not a jpeg").unwrap();
    assert_eq!(
        Details::load(p.to_str().unwrap(), "", true)
            .art
            .unwrap()
            .dimensions(),
        (70, 36)
    );
}

fn local_favorites(a: &mut App) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    a.favorites = Favorites::open(dir.path().join("favorites.json"));
    a.favorites.load().unwrap();
    dir
}

#[test]
fn favorite_persists_by_path_across_restart_duplicate_titles_and_rescan() {
    let mut a = fixture();
    let dir = local_favorites(&mut a);
    Arc::make_mut(&mut a.songs)[1].title = "Zoo".into();
    a.toggle_favorite(1);
    assert!(!a.is_favorite(0) && a.is_favorite(1));
    let mut b = fixture();
    b.favorites = Favorites::open(dir.path().join("favorites.json"));
    b.favorites.load().unwrap();
    b.install_library(vec![song("Zoo"), song("Other")].into(), true);
    b.show_favorites(true);
    assert!(b.list().is_empty());
    b.install_library(vec![song("Bee"), song("Zoo")].into(), true);
    assert_eq!(b.list(), [0]);
    b.toggle_favorite(0);
    assert!(b.list().is_empty());
    a.favorites.load().unwrap();
    assert!(!a.is_favorite(1));
}

#[test]
fn favorite_file_errors_do_not_destroy_or_misrepresent_favorites() {
    let mut a = fixture();
    let dir = local_favorites(&mut a);
    let file = dir.path().join("favorites.json");
    a.toggle_favorite(1);
    std::fs::write(&file, b"[broken").unwrap();
    a.toggle_favorite(1);
    assert!(a.is_favorite(1) && a.message.contains("未更改"));
    assert_eq!(std::fs::read(&file).unwrap(), b"[broken");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    a.toggle_favorite(0);
    assert!(!a.is_favorite(0));
}

#[test]
fn favorites_use_selection_in_lists_and_playing_song_on_cover_and_lyrics() {
    let mut a = playing(1);
    let _dir = local_favorites(&mut a);
    a.focus(Some(2));
    input(&mut a, KeyCode::Char('s'));
    assert!(a.is_favorite(2) && !a.is_favorite(1));
    input(&mut a, KeyCode::Char('z'));
    input(&mut a, KeyCode::Char('s'));
    assert!(a.is_favorite(1) && a.is_favorite(2));
    input(&mut a, KeyCode::Esc);
    a.set_view(View::Lyrics);
    input(&mut a, KeyCode::Char('s'));
    assert!(!a.is_favorite(1) && a.is_favorite(2));
    a.set_view(View::Queue);
    input(&mut a, KeyCode::Char('s'));
    assert!(a.is_favorite(1));
    input(&mut a, KeyCode::Char('/'));
    for c in ['s', 'b'] {
        input(&mut a, KeyCode::Char(c));
    }
    assert_eq!(a.search_query, "sb");
    assert_eq!(a.view, View::Library);
    assert_eq!(a.state, State::Paused);
}

#[test]
fn favorites_search_sort_remove_and_empty_state_recover() {
    let mut a = fixture();
    let _dir = local_favorites(&mut a);
    for id in [2, 1] {
        a.toggle_favorite(id);
    }
    input(&mut a, KeyCode::Char('b'));
    assert_eq!(a.list(), [2, 1]);
    a.sort(SortMode::Artist);
    assert_eq!(a.list(), [2, 1]);
    input(&mut a, KeyCode::Char('/'));
    input(&mut a, KeyCode::Char('e'));
    assert_eq!(a.list(), [1]);
    input(&mut a, KeyCode::Esc);
    assert_eq!(a.list(), [2, 1]);
    input(&mut a, KeyCode::End);
    input(&mut a, KeyCode::Char('s'));
    assert_eq!((a.selected(), a.selected_index), (Some(2), 0));
    input(&mut a, KeyCode::Char('s'));
    assert!(a.list().is_empty());
    input(&mut a, KeyCode::Esc);
    assert_eq!(a.view, View::Library);
    assert_eq!(a.list().len(), 3);
}

#[test]
fn playing_favorites_commits_an_independent_queue_only_after_decode() {
    let mut a = playing(0);
    let _dir = local_favorites(&mut a);
    for id in [2, 1] {
        a.toggle_favorite(id);
    }
    a.show_favorites(true);
    let before = a.queue.clone();
    a.focus(Some(1));
    input(&mut a, KeyCode::Enter);
    assert_eq!(a.queue, before);
    assert_eq!(
        a.pending.as_ref().unwrap().replace.as_deref(),
        Some(&[2, 1][..])
    );
    a.cancel_request();
    assert_eq!(a.queue, before);
    input(&mut a, KeyCode::Enter);
    settle(&mut a);
    assert_eq!(a.queue, [2, 1]);
    assert_eq!(a.queue_pos, Some(1));
    assert!(a.limited && a.view == View::Favorites);
    a.toggle_favorite(1);
    assert_eq!(a.current, Some(1));
    assert_eq!(a.list(), [2]);
    assert_eq!(a.queue, [2, 1]);
    a.set_view(View::Queue);
    input(&mut a, KeyCode::Char('F'));
    assert_eq!(a.queue, before);
    assert_eq!(a.state, State::Playing);
}

#[test]
fn star_click_does_not_select_start_or_double_click_a_song() {
    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    let mut a = playing(1);
    let _dir = local_favorites(&mut a);
    a.focus(Some(1));
    for (w, h) in [(36, 12), (42, 20), (61, 24), (82, 28), (120, 30), (160, 40)] {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| Ui::render(f, &mut a)).unwrap();
        let (r, act) = a
            .hits
            .iter()
            .copied()
            .find(|(r, act)| {
                r.y >= a.song_rows.y
                    && r.y < a.song_rows.bottom()
                    && matches!(act,Action::Favorite(id) if *id!=1)
            })
            .expect("an unselected song has a visible favorite button");
        let row = r.y;
        let id = a.list()[a.scroll_offset + (row - a.song_rows.y) as usize];
        assert_eq!(act, Action::Favorite(id));
        for expected in [true, false] {
            a.mouse_event(MouseEvent {
                kind: MouseEventKind::Down(MouseButton::Left),
                column: r.x + 1,
                row,
                modifiers: KeyModifiers::NONE,
            });
            t.draw(|f| Ui::render(f, &mut a)).unwrap();
            assert_eq!(
                t.backend().buffer()[(r.x + 1, row)].symbol(),
                if expected { "★" } else { "☆" }
            );
            assert_eq!(a.is_favorite(id), expected);
            assert!(!a.is_favorite(1));
            assert_eq!(a.selected(), Some(1));
            assert_eq!(a.current, Some(1));
            assert!(a.pending.is_none());
        }
    }
}

#[test]
fn smtc_pause_and_play_are_explicit_and_leave_search_intact() {
    use media::{handle, Command::*};
    let mut a = playing(1);
    a.pos = Duration::from_secs(73);
    input(&mut a, KeyCode::Char('/'));
    handle(&mut a, Pause);
    assert_eq!(a.pos, Duration::from_secs(73));
    handle(&mut a, Play);
    handle(&mut a, Play);
    assert_eq!(a.pending.as_ref().unwrap().at, Duration::from_secs(73));
    settle(&mut a);
    handle(&mut a, Play);
    assert!(a.pending.is_none());
    assert_eq!(a.state, State::Playing);
    handle(&mut a, Next);
    assert!(a.pending.is_some());
    handle(&mut a, Pause);
    assert!(a.pending.is_none());
    assert_eq!(a.state, State::Paused);
    handle(&mut a, Stop);
    assert_eq!(
        (a.pos, a.current, a.state),
        (Duration::ZERO, Some(1), State::Ended)
    );
    handle(&mut a, Play);
    assert_eq!(a.pending.as_ref().unwrap().at, Duration::ZERO);
    assert_eq!(a.mode, Mode::Search);
}

#[test]
fn smtc_next_previous_and_seek_share_the_active_queue() {
    use media::{handle, Command::*};
    let mut a = playing(1);
    a.queue = vec![1, 0];
    a.sync_queue();
    handle(
        &mut a,
        Seek {
            epoch: 0,
            at: Duration::from_millis(12840),
        },
    );
    assert_eq!(a.pos, Duration::from_millis(12840));
    assert_eq!(a.state, State::Paused);
    handle(&mut a, Next);
    handle(
        &mut a,
        Seek {
            epoch: 0,
            at: Duration::from_secs(98),
        },
    );
    assert_eq!(a.pending.as_ref().unwrap().id, 0);
    settle(&mut a);
    handle(
        &mut a,
        Seek {
            epoch: 0,
            at: Duration::from_secs(98),
        },
    );
    assert!(a.pending.is_none());
    handle(
        &mut a,
        Seek {
            epoch: 1,
            at: Duration::from_secs(999),
        },
    );
    assert_eq!(
        a.pending.as_ref().unwrap().at,
        Duration::from_millis(199960)
    );
    a.cancel_request();
    handle(&mut a, Previous);
    assert_eq!(a.pending.as_ref().unwrap().id, 1);
    a.stop_playback();
    handle(&mut a, Play);
    assert!(a.pending.is_none());
}

#[test]
fn smtc_updates_coalesce_animation_frames_but_include_covers_and_seeks() {
    use media::{from_ticks, ticks, Stamp};
    let old: Config = toml::from_str("mouse = true").unwrap();
    assert!(old.smtc);
    let off: Config = toml::from_str("smtc = false").unwrap();
    assert!(!off.smtc);
    let mut a = playing(1);
    a.state = State::Playing;
    a.pos = Duration::from_millis(3000);
    let original = Stamp::read(&a);
    a.preview = Some(Duration::from_secs(49));
    a.pos += Duration::from_millis(990);
    assert_eq!(Stamp::read(&a), original);
    a.details.art = Some(image::RgbImage::new(8, 8).into());
    assert_ne!(original, Stamp::read(&a));
    let with_art = Stamp::read(&a);
    a.pos += Duration::from_millis(25);
    assert_ne!(with_art, Stamp::read(&a));
    a.state = State::Paused;
    let paused = Stamp::read(&a);
    a.pos += Duration::from_millis(45);
    assert_ne!(paused, Stamp::read(&a));
    assert_eq!(ticks(Duration::from_secs(1)), 10_000_000);
    assert_eq!(from_ticks(ticks(a.pos)), a.pos);
    assert_eq!(from_ticks(-1), Duration::ZERO);
    assert_eq!(ticks(Duration::MAX), i64::MAX);
    assert_eq!(ticks(from_ticks(i64::MAX)), i64::MAX);
    a.stop_playback();
    assert!(Stamp::read(&a).is_none());
}

fn write_silence(path: &Path) -> String {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut bytes = b"RIFF".to_vec();
    bytes.extend(32036u32.to_le_bytes());
    bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    bytes.extend(8000u32.to_le_bytes());
    bytes.extend(32000u32.to_le_bytes());
    bytes.extend(b"\x04\0\x10\0data");
    bytes.extend(32000u32.to_le_bytes());
    bytes.resize(32044, 0);
    std::fs::write(path, bytes).unwrap();
    normal(path)
}
fn scan_done(a: &mut App) {
    let stop = Instant::now() + Duration::from_secs(6);
    while a.scan.is_some() {
        assert!(Instant::now() < stop, "scan did not finish");
        a.poll_scan();
        std::thread::sleep(Duration::from_millis(3));
    }
}
fn cross_setup() -> (tempfile::TempDir, App, String, String, String) {
    let root = tempfile::tempdir().unwrap();
    let p = root.path();
    let local = write_silence(&p.join("本地/海岸.wav"));
    write_silence(&p.join("本地/远方.wav"));
    let other = write_silence(&p.join("别处/海岸.wav"));
    let missing = p
        .join("移动硬盘/01-offline.wav")
        .to_string_lossy()
        .into_owned();
    let f = p.join("favorites.json");
    // 0.2.4 stored a single JSON array. Include a duplicate and an offline path.
    std::fs::write(
        &f,
        serde_json::to_vec(&[&local, &other, &missing, &other]).unwrap(),
    )
    .unwrap();
    let mut a = App::default();
    a.favorites = Favorites::open(f);
    a.favorites.load().unwrap();
    a.config.music_folder = normal(&p.join("本地"));
    a.start_scan(true);
    scan_done(&mut a);
    (root, a, local, other, missing)
}

#[test]
fn global_favorites_share_one_file_without_mixing_local_search_or_cache() {
    let (_dir, mut a, local, other, _missing) = cross_setup();
    assert_eq!(
        (a.local_count(), a.external_count, a.offline_count),
        (2, 2, 1)
    );
    assert_eq!(a.list().len(), 2);
    assert_eq!(a.queue.len(), 2);
    let cache = std::fs::read_to_string(cache_path(&a.config.music_folder)).unwrap();
    assert!(!cache.contains("别处") && !cache.contains("移动硬盘"));
    a.snapshot();
    assert_eq!(a.config.recent[0].count, 2);
    a.search_query = "ha".to_owned();
    a.apply_filter();
    assert_eq!(a.list().len(), 1);
    assert_eq!(a.songs[a.list()[0]].path, local);
    input(&mut a, KeyCode::Char('b'));
    assert_eq!(a.list().len(), 2);
    assert!(a.list().iter().any(|&id| a.songs[id].path == other));
    a.sort(SortMode::Folder);
    assert_eq!(a.list().len(), 2);
    a.search_query.clear();
    a.apply_filter();
    assert_eq!(a.list().len(), 3);
    a.use_results();
    settle(&mut a);
    assert_eq!(a.queue.len(), 2);
    assert!(a.queue.iter().all(|&id| a.available(id)));
    a.reset_queue();
    assert!(a.queue.iter().all(|&id| id < a.local_count()));
}

#[test]
fn offline_favorite_is_removable_skipped_and_recovers_after_rescan() {
    let (_dir, mut a, _, _, missing) = cross_setup();
    a.show_favorites(true);
    let id = a.songs.iter().position(|s| s.path == missing).unwrap();
    a.focus(Some(id));
    a.play_selected();
    assert!(a.pending.is_none() && a.message.contains("离线"));
    a.insert_next(id);
    assert!(a.forced.is_none());
    a.use_results();
    assert_eq!(
        a.pending.as_ref().unwrap().replace.as_ref().unwrap().len(),
        2
    );
    a.cancel_request();
    write_silence(Path::new(&missing));
    a.start_scan(false);
    scan_done(&mut a);
    assert_eq!((a.offline_count, a.list().len()), (0, 3));
    std::fs::remove_file(&missing).unwrap();
    a.start_scan(false);
    scan_done(&mut a);
    assert_eq!(a.offline_count, 1);
    let id = a.songs.iter().position(|s| s.path == missing).unwrap();
    a.toggle_favorite(id);
    assert_eq!(a.list().len(), 2);
    a.favorites.load().unwrap();
    assert!(!a.favorites.contains(&missing));
}

#[test]
fn cross_library_enqueue_is_deferred_until_next_and_survives_rescan() {
    let (_dir, mut a, local, other, _) = cross_setup();
    let playing = a.songs.iter().position(|s| s.path == local).unwrap();
    let selected = a.songs.iter().position(|s| s.path == other).unwrap();
    a.current = Some(playing);
    a.state = State::Playing;
    a.pos = Duration::from_millis(600);
    a.sync_queue();
    a.show_favorites(true);
    a.focus(Some(selected));
    input(&mut a, KeyCode::Char('a'));
    input(&mut a, KeyCode::Char('a'));
    assert_eq!(a.current, Some(playing));
    assert!(a.pending.is_none());
    assert_eq!(a.pos, Duration::from_millis(600));
    assert_eq!(a.queue.iter().filter(|&&i| i == selected).count(), 1);
    assert_eq!(a.upcoming(true), Some(selected));
    input(&mut a, KeyCode::Char('n'));
    assert_eq!(a.pending.as_ref().unwrap().id, selected);
    settle(&mut a);
    assert_eq!(a.current, Some(selected));
    a.toggle_favorite(selected);
    a.start_scan(false);
    scan_done(&mut a);
    assert_eq!(a.songs[a.current.unwrap()].path, other);
    assert_eq!(a.state, State::Playing);
    assert_eq!(a.list().len(), 2);
}

#[test]
fn restore_external_track_and_favorites_when_previous_folder_is_missing() {
    let (dir, mut a, _, other, _) = cross_setup();
    a.config.last_song_path = other.clone();
    a.restore = true;
    a.start_scan(false);
    scan_done(&mut a);
    assert!(a.view == View::Favorites && a.limited);
    assert_eq!(a.songs[a.current.unwrap()].path, other);
    assert_eq!(a.queue.len(), 2);
    let mut b = App::default();
    b.favorites = Favorites::open(dir.path().join("favorites.json"));
    b.favorites.load().unwrap();
    b.config.music_folder = dir.path().join("missing").to_string_lossy().into_owned();
    b.start_scan(true);
    scan_done(&mut b);
    assert!(b.view == View::Favorites && b.local_count() == 0);
    assert_eq!(b.list().len(), 3);
    assert_eq!(b.offline_count, 1);
}

#[test]
fn sidebar_keyboard_mouse_and_config_preserve_selection_and_lyrics() {
    let old: Config = toml::from_str("cover = true").unwrap();
    assert!(old.sidebar);
    let mut a = lyric_app("[00:00.00]甲 / 乙\n[00:04.00]丙 / 丁");
    a.pos = Duration::from_secs(1);
    let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
    for view in [View::Library, View::Queue] {
        a.set_view(view);
        let selected = a.selected();
        t.draw(|f| Ui::render(f, &mut a)).unwrap();
        assert_eq!(a.song_rows.width, 72);
        assert!(a.hits.iter().any(|(_, act)| *act == Action::Cover));
        input(&mut a, KeyCode::Char('i'));
        t.draw(|f| Ui::render(f, &mut a)).unwrap();
        assert_eq!(a.song_rows.width, 120);
        assert_eq!(a.selected(), selected);
        assert_eq!(a.lyric_motion(a.pos), LyricMotion::default());
        assert!(!a
            .hits
            .iter()
            .any(|(_, act)| matches!(act, Action::Cover | Action::Cue(_))));
        let saved: Config = toml::from_str(&toml::to_string(&a.config).unwrap()).unwrap();
        assert!(!saved.sidebar);
        let (r, _) = a
            .hits
            .iter()
            .find(|(_, act)| *act == Action::Sidebar)
            .copied()
            .unwrap();
        a.mouse_event(crossterm::event::MouseEvent {
            kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            column: r.x,
            row: r.y,
            modifiers: KeyModifiers::NONE,
        });
        t.draw(|f| Ui::render(f, &mut a)).unwrap();
        assert_eq!(a.song_rows.width, 72);
        assert_eq!(a.selected(), selected);
    }
    input(&mut a, KeyCode::Char('i'));
    a.set_view(View::Lyrics);
    t.draw(|f| Ui::render(f, &mut a)).unwrap();
    assert!(a.hits.iter().any(|(_, act)| matches!(act, Action::Cue(_))));
    input(&mut a, KeyCode::Char('/'));
    input(&mut a, KeyCode::Char('i'));
    assert_eq!(a.search_query, "i");
    assert!(!a.config.sidebar);
}

#[test]
fn seek_release_frame_stays_at_preview_for_click_and_drag() {
    use crossterm::event::{MouseButton::Left, MouseEvent, MouseEventKind as M};
    for drag in [false, true] {
        for view in [View::Library, View::Lyrics] {
            let mut a = playing(1);
            a.set_view(view);
            a.rate = 44100;
            a.state = State::Playing;
            a.pos = Duration::from_secs(19);
            a.details.lyrics.lyrics =
                crate::lyrics::parse_lrc("[00:00.00]旧位置\n[01:00.00]新位置\n[02:50.00]下一句");
            let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
            t.draw(|f| Ui::render(f, &mut a)).unwrap();
            let (r, _) = *a.hits.iter().find(|(_, act)| *act == Action::Seek).unwrap();
            let target_x = r.x + 3 * r.width / 4;
            let mouse = |a: &mut App, kind, column| {
                a.mouse_event(MouseEvent {
                    kind,
                    column,
                    row: r.y,
                    modifiers: KeyModifiers::NONE,
                });
            };
            mouse(&mut a, M::Down(Left), if drag { r.x + 1 } else { target_x });
            if drag {
                mouse(&mut a, M::Drag(Left), target_x);
            }
            t.draw(|f| Ui::render(f, &mut a)).unwrap();
            let preview = t.backend().buffer().clone();
            let target = a.shown_pos();
            assert!((148..=153).contains(&target.as_secs()));
            mouse(&mut a, M::Up(Left), target_x);
            // Leave the decoder reply queued to expose the intermediate frame.
            assert_eq!(a.shown_pos(), target);
            assert_eq!(a.pending.as_ref().unwrap().at, target);
            t.draw(|f| Ui::render(f, &mut a)).unwrap();
            let changed = preview
                .content
                .iter()
                .zip(&t.backend().buffer().content)
                .filter(|(before, after)| before != after)
                .count();
            assert_eq!(changed, 0, "{view:?} drag={drag}");
            settle(&mut a);
            assert_eq!(a.shown_pos(), target);
            assert_eq!(a.state, State::Playing);
        }
    }
}

#[test]
fn tab_cycle_includes_empty_favorites_and_both_reverse_key_shapes() {
    let mut a = playing(1);
    a.focus(Some(0));
    let queue = a.queue.clone();
    for _ in 0..2 {
        for want in [View::Queue, View::Lyrics, View::Favorites, View::Library] {
            input(&mut a, KeyCode::Tab);
            assert_eq!(a.view, want);
            if want == View::Favorites {
                assert!(a.list().is_empty());
            }
        }
    }
    assert_eq!(a.selected(), Some(0));
    for key in [
        KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Tab, KeyModifiers::SHIFT),
    ] {
        for want in [View::Favorites, View::Lyrics, View::Queue, View::Library] {
            a.key(key);
            assert_eq!(a.view, want);
        }
    }
    assert_eq!(a.selected(), Some(0));
    assert_eq!(a.queue, queue);
    assert_eq!(a.current, Some(1));
}

#[test]
fn header_footer_and_b_agree_on_favorites_and_restore_independent_selections() {
    let mut a = playing(0);
    let _dir = local_favorites(&mut a);
    a.toggle_favorite(2);
    a.toggle_favorite(1);
    a.focus(Some(0));
    a.message.clear();
    let mut t = Terminal::new(TestBackend::new(172, 32)).unwrap();
    let mut draw = |a: &mut App| t.draw(|f| Ui::render(f, a)).map(|_| ()).unwrap();
    draw(&mut a);
    for v in View::TABS {
        assert!(a
            .hits
            .iter()
            .any(|(r, k)| r.y == 1 && *k == Action::View(v)));
    }
    for want in [View::Queue, View::Lyrics, View::Favorites, View::Library] {
        draw(&mut a);
        let action = a
            .hits
            .iter()
            .find(|(r, k)| r.y == 31 && *k == Action::View(want))
            .unwrap()
            .1;
        a.action(action);
        assert_eq!(a.view, want);
        if want == View::Favorites {
            assert_eq!(a.list(), [2, 1]);
            a.focus(Some(1));
        }
    }
    assert_eq!(a.selected(), Some(0));
    input(&mut a, KeyCode::Char('b'));
    assert_eq!(a.selected(), Some(1));
    a.action(Action::View(View::Favorites));
    assert_eq!(a.view, View::Favorites);
    input(&mut a, KeyCode::Char('b'));
    assert_eq!(a.selected(), Some(0));
}

#[test]
fn controls_have_only_mode_transport_and_volume_at_all_widths() {
    let mut a = playing(1);
    a.state = State::Playing;
    a.volume = 100;
    a.duration = Duration::from_secs(7500);
    for w in [36, 37, 40, 43, 44, 50, 57, 58, 64, 73, 82, 120, 170] {
        let mut t = Terminal::new(TestBackend::new(w, 24)).unwrap();
        for mode in [
            PlayMode::None,
            PlayMode::Single,
            PlayMode::All,
            PlayMode::Shuffle,
        ] {
            a.play_mode = mode;
            a.pos = Duration::from_secs(5);
            t.draw(|f| Ui::render(f, &mut a)).unwrap();
            let mut hits: Vec<_> = a.hits.iter().copied().filter(|(r, _)| r.y == 22).collect();
            hits.sort_by_key(|(r, _)| r.x);
            assert_eq!(hits[0].1, Action::Repeat);
            assert_eq!(hits[0].0.x, 2);
            assert!(
                hits.windows(2).all(|p| p[0].0.right() <= p[1].0.x),
                "w={w} {hits:?}"
            );
            assert!(hits.iter().all(|(_, act)| matches!(
                act,
                Action::Repeat
                    | Action::Prev
                    | Action::Toggle
                    | Action::Next
                    | Action::Mute
                    | Action::Volume
            )));
            assert_eq!(t.backend().buffer()[(w / 2, 22)].symbol(), "■");
            let row: String = (0..w)
                .map(|x| t.backend().buffer()[(x, 22)].symbol())
                .collect();
            assert!(!row.contains("Bee") && !row.contains("Art"));
            let r = a
                .hits
                .iter()
                .find(|(_, act)| *act == Action::Seek)
                .unwrap()
                .0;
            a.pos = Duration::from_secs(7230);
            t.draw(|f| Ui::render(f, &mut a)).unwrap();
            assert!(a.hits.contains(&(r, Action::Seek)));
            a.action(hits[0].1);
            assert_eq!(a.play_mode, mode.next());
        }
    }
}

#[test]
fn seek_cancel_replacement_and_pause_do_not_rewind_or_lose_target() {
    let mut a = playing(1);
    a.state = State::Playing;
    a.pos = Duration::from_secs(7);
    a.preview_seek(Duration::from_secs(70), false);
    a.apply_seek();
    assert!(!a.loading_track());
    input(&mut a, KeyCode::Char('l'));
    assert_eq!(a.shown_pos(), Duration::from_secs(75));
    a.apply_seek();
    input(&mut a, KeyCode::Esc);
    assert_eq!(a.shown_pos(), Duration::from_secs(7));
    for system in [false, true] {
        a.state = State::Playing;
        a.pos = Duration::from_secs(7);
        a.preview_seek(Duration::from_secs(101), false);
        a.apply_seek();
        if system {
            media::handle(&mut a, media::Command::Pause);
        } else {
            a.toggle();
        }
        assert_eq!(a.state, State::Paused);
        assert_eq!(a.pos, Duration::from_secs(101));
        assert!(a.pending.is_none());
    }
    a.next(false);
    assert!(a.loading_track());
    assert_eq!(a.shown_pos(), Duration::from_secs(101));
}

fn search_fixture() -> App {
    let mut a = App::default();
    a.install_library(
        ["01 Mix", "02 Other", "03 Mix", "04 Other", "05 Mix"]
            .iter()
            .map(|s| song(s))
            .collect::<Vec<_>>()
            .into(),
        true,
    );
    a.current = Some(1);
    a.state = State::Paused;
    a.sync_queue();
    a.history.push(3);
    input(&mut a, KeyCode::Char('/'));
    a.paste("mix");
    input(&mut a, KeyCode::Down);
    assert_eq!(a.selected(), Some(2));
    a
}

#[test]
fn search_pick_enter_and_double_click_pin_the_playable_result_order() {
    for via in 0..3 {
        let mut a = search_fixture();
        match via {
            0 => input(&mut a, KeyCode::Enter),
            1 => {
                input(&mut a, KeyCode::Tab);
                input(&mut a, KeyCode::Enter);
            }
            _ => {
                a.action(Action::Row(1));
                a.action(Action::Row(1));
            }
        }
        assert_eq!(a.queue, [0, 1, 2, 3, 4]);
        assert_eq!(
            a.pending.as_ref().unwrap().replace.as_deref(),
            Some(&[0, 2, 4][..])
        );
        settle(&mut a);
        assert_eq!(a.view, View::Library);
        assert_eq!(a.current, Some(2));
        assert_eq!(a.queue, [0, 2, 4]);
        assert!(a.limited && a.history.is_empty());
        input(&mut a, KeyCode::Esc);
        assert_eq!(a.list().len(), 5);
        input(&mut a, KeyCode::Char('p'));
        settle(&mut a);
        assert_eq!(a.current, Some(0));
        input(&mut a, KeyCode::Char('n'));
        settle(&mut a);
        assert_eq!(a.current, Some(2));
        media::handle(&mut a, media::Command::Next);
        settle(&mut a);
        assert_eq!(a.current, Some(4));
        assert!(a.upcoming(true).is_none());
        a.focus(Some(1));
        a.play_selected();
        settle(&mut a);
        assert!(!a.limited);
        assert_eq!(a.queue, [0, 1, 2, 3, 4]);
    }
}

#[test]
fn search_queue_survives_rapid_transport_and_is_not_committed_on_cancel() {
    let mut a = search_fixture();
    input(&mut a, KeyCode::Enter);
    a.next(false);
    assert_eq!(a.pending.as_ref().unwrap().id, 4);
    a.cancel_request();
    assert_eq!(a.queue, [0, 1, 2, 3, 4]);
    assert_eq!(a.current, Some(1));
    a.play_selected();
    a.previous();
    assert_eq!(a.pending.as_ref().unwrap().id, 0);
    a.next(false);
    a.next(false);
    a.next(false);
    settle(&mut a);
    assert_eq!(a.queue, [0, 2, 4]);
    assert_eq!(a.current, Some(4));
    assert_eq!(a.queue_pos, Some(2));
}

#[test]
fn focus_has_only_art_and_lyrics_and_returns_without_changing_the_page() {
    let mut a = lyric_app("[00:00.00]原文 / 译文\n[00:04.00]最后一句");
    a.set_view(View::Queue);
    a.config.sidebar = false;
    a.pos = Duration::from_secs(1);
    a.details.art = Some(image::RgbImage::from_pixel(25, 25, image::Rgb([218, 10, 15])).into());
    let origin = (a.selected(), a.current, a.view, a.shown_pos());
    for (w, h) in [
        (36, 10),
        (48, 22),
        (72, 16),
        (75, 45),
        (90, 20),
        (120, 30),
        (164, 54),
    ] {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        input(&mut a, KeyCode::Char('v'));
        assert_eq!(a.mode, Mode::Focus);
        t.draw(|f| Ui::render(f, &mut a)).unwrap();
        let buf = t.backend().buffer();
        assert!(buf
            .content
            .iter()
            .any(|c| c.bg == ratatui::style::Color::Rgb(218, 10, 15)));
        assert!(a.lyrics_visible());
        assert!(buf.content.iter().any(|c| c.symbol() == "原"));
        assert!(buf.content.iter().any(|c| c.symbol() == "译"));
        assert!(!buf
            .content
            .iter()
            .any(|c| matches!(c.symbol(), "━" | "▶" | "■" | "星" | "☆" | "B" | "曲")));
        assert!(a.hits.iter().all(|(_, k)| matches!(k, Action::Cue(_))));
        input(&mut a, KeyCode::Tab);
        assert_eq!(a.mode, Mode::Focus);
        input(&mut a, KeyCode::Esc);
        assert_eq!((a.selected(), a.current, a.view, a.shown_pos()), origin);
        assert_eq!(a.mode, Mode::Normal);
    }
    input(&mut a, KeyCode::F(11));
    a.details.lyrics = Default::default();
    let mut term = Terminal::new(TestBackend::new(100, 26)).unwrap();
    term.draw(|f| Ui::render(f, &mut a)).unwrap();
    assert!(a.hits.is_empty());
    assert!(term
        .backend()
        .buffer()
        .content
        .iter()
        .all(|cell| cell.symbol() == " "));
    input(&mut a, KeyCode::Char('v'));
    assert_eq!(a.mode, Mode::Normal);
    input(&mut a, KeyCode::Char('/'));
    input(&mut a, KeyCode::Char('v'));
    assert_eq!(a.search_query, "v");
}

#[test]
fn old_cover_survives_decode_and_stale_reply_cannot_win() {
    use std::sync::mpsc;
    let mut a = playing(1);
    let previous = Arc::new(image::RgbImage::from_pixel(
        20,
        20,
        image::Rgb([16, 22, 83]),
    ));
    a.details.art = Some(previous.clone());
    a.details.lyrics.lyrics = crate::lyrics::parse_lrc("[00:00.00]旧词");
    let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
    t.draw(|f| Ui::render(f, &mut a)).unwrap();
    assert!(a.details.rendered.is_some());
    let old_key = media::Stamp::read(&a);
    a.load_details(1);
    let (old_tx, old_rx) = mpsc::channel();
    a.details_rx = Some(old_rx);
    a.poll_audio();
    assert!(a.details.lyrics.is_empty());
    assert!(Arc::ptr_eq(&previous, a.details.art.as_ref().unwrap()));
    assert_ne!(old_key, media::Stamp::read(&a));
    t.draw(|f| Ui::render(f, &mut a)).unwrap();
    assert_eq!(
        t.backend().buffer()[(96, 10)].bg,
        ratatui::style::Color::Rgb(16, 22, 83)
    );
    a.load_details(0);
    assert!(old_tx.send(Details::default()).is_err());
    let (tx, rx) = mpsc::channel();
    a.details_rx = Some(rx);
    let fresh = Arc::new(image::RgbImage::from_pixel(
        16,
        16,
        image::Rgb([250, 123, 32]),
    ));
    tx.send(Details {
        art: Some(fresh.clone()),
        ..Details::default()
    })
    .unwrap();
    a.poll_audio();
    assert!(Arc::ptr_eq(&fresh, a.details.art.as_ref().unwrap()));
    assert!(a.details.rendered.is_none());
    t.draw(|f| Ui::render(f, &mut a)).unwrap();
    assert_eq!(
        t.backend().buffer()[(96, 10)].bg,
        ratatui::style::Color::Rgb(250, 123, 32)
    );
    let (tx, rx) = mpsc::channel();
    a.details_rx = Some(rx);
    tx.send(Details::default()).unwrap();
    a.poll_audio();
    assert!(a.details.art.is_none());
    t.draw(|f| Ui::render(f, &mut a)).unwrap();
    assert!(a.details.rendered.is_some());
    assert_ne!(
        t.backend().buffer()[(96, 10)].bg,
        ratatui::style::Color::Rgb(250, 123, 32)
    );
}

#[test]
fn square_pause_and_play_stay_centered_and_use_theme_colors() {
    use ratatui::style::Color;
    use unicode_width::UnicodeWidthStr;

    let mut a = playing(1);
    let _dir = local_favorites(&mut a);
    a.toggle_favorite(1);
    a.config.themecolor = "31CD84".into();
    let accent = Color::Rgb(49, 205, 132);
    for view in View::TABS {
        a.set_view(view);
        a.focus(Some(1));
        for w in [36, 43, 60, 79, 80, 119, 120] {
            let mut t = Terminal::new(TestBackend::new(w, 24)).unwrap();
            let r = Rect::new(w / 2 - 2, 22, 5, 1);
            for state in [State::Playing, State::Paused, State::Playing] {
                a.state = state;
                t.draw(|f| Ui::render(f, &mut a)).unwrap();
                let buf = t.backend().buffer();
                assert!(a.hits.contains(&(r, Action::Toggle)));
                let button: String = (r.x..r.right())
                    .map(|x| {
                        let cell = &buf[(x, r.y)];
                        assert_eq!(cell.bg, accent);
                        if cell.symbol() != " " {
                            assert_eq!(x, w / 2);
                            assert_eq!(cell.fg, Color::Rgb(15, 22, 27));
                        }
                        cell.symbol()
                    })
                    .collect();
                assert_eq!(
                    button,
                    if state == State::Playing {
                        "  ■  "
                    } else {
                        "  ▶  "
                    }
                );
                assert_eq!(button.width(), 5);
                if view != View::Lyrics {
                    let y = a.song_rows.y + a.selected_index as u16;
                    let x = if a.song_rows.width < 60 { 2 } else { 3 };
                    let expected = if state == State::Playing {
                        ["▶", " "]
                    } else {
                        ["■", " "]
                    };
                    for (dx, symbol) in expected.iter().enumerate() {
                        let cell = &buf[(x + dx as u16, y)];
                        assert_eq!(cell.symbol(), *symbol);
                        if !symbol.trim().is_empty() {
                            assert_eq!(cell.fg, accent);
                            assert_eq!(cell.bg, buf[(x + 2, y)].bg);
                        }
                    }
                }
                assert!(!buf
                    .content
                    .iter()
                    .any(|cell| cell.symbol() == "\u{23F8}" || cell.symbol().contains('\u{FE0F}')));
            }
        }
    }
}

#[test]
fn pause_output_is_a_plain_square_without_emoji_or_variation_selectors() {
    use ratatui::backend::{Backend, CrosstermBackend};
    let mut a = playing(1);
    let mut t = Terminal::new(TestBackend::new(120, 30)).unwrap();
    for state in [State::Paused, State::Playing] {
        a.state = state;
        t.draw(|f| Ui::render(f, &mut a)).unwrap();
        let buf = t.backend().buffer();
        let row = a.song_rows.y + 1;
        let cells = [(3, row, &buf[(3, row)]), (60, 28, &buf[(60, 28)])];
        let mut output = Vec::new();
        CrosstermBackend::new(&mut output)
            .draw(cells.into_iter())
            .unwrap();
        let text = std::str::from_utf8(&output).unwrap();
        assert_eq!(text.matches('\u{25A0}').count(), 1);
        assert!(!text.contains(['\u{23F8}', '\u{23F9}', '\u{FE0E}', '\u{FE0F}', '❚']));
        assert_eq!(text.matches('▶').count(), 1);
    }
}
