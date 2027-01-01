//! Unit tests of the settings window.

use super::*;

    #[test]
    fn clips_have_a_game_and_a_size() {
        let folder = Path::new("D:\\Clips");
        assert_eq!(game_of(Path::new("D:\\Clips\\VALORANT\\a.mp4"), folder), Some("VALORANT".into()));
        assert_eq!(game_of(Path::new("D:\\Clips\\a.mp4"), folder), None);
        assert_eq!([300_000, 50 << 20, 1500 << 20].map(file_size), ["1 MB", "50 MB", "1.5 GB"]);
    }

    #[test]
    fn round_corners_are_cut_off() {
        let area = RECT { left: 10, top: 10, right: 50, bottom: 40 };
        for (x, y) in [(10, 10), (49, 10), (10, 39), (49, 39)] {
            assert!(!inside(&area, 7, x, y));
        }
        for (x, y) in [(10, 20), (30, 10), (49, 25), (13, 13), (30, 39)] {
            assert!(inside(&area, 7, x, y));
        }
    }

    #[test]
    fn deleting_a_screenshot_keeps_the_clip_with_its_name() {
        let shot = Path::new(r"C:\Clips\PUBG\PUBG 2027-01-01 10-00-00.png");
        assert_eq!(files_of(shot), [shot]);
        assert_eq!(files_of(&shot.with_extension("mp4")).len(), 4);
    }

    #[test]
    fn every_setting_is_explained_at_its_own_name() {
        for (width, height) in [MIN, (WIDTH, HEIGHT), (1400, 900)] {
            let at = Layout { width, height, scroll: 0, footer: false, shots: false, cut: (0.0, 1.0) };
            for page in [RECORDING, SOUND, HOTKEYS, APP, HELP] {
                let items: Vec<_> = ITEMS.iter().filter(|(i, p, _)| *p == page && *i != Update).map(|i| i.0).collect();
                let areas: Vec<_> = items.iter().flat_map(|i| [at.name_area(*i), at.area(*i)]).collect();
                assert!(items.iter().all(|i| about(*i).is_some()));
                for (n, a) in areas.iter().enumerate() {
                    assert!(a[0] < a[2] && a[1] < a[3], "{:?}", items[n / 2]);
                    for b in &areas[..n] {
                        assert!(a[0] >= b[2] || b[0] >= a[2] || a[1] >= b[3] || b[1] >= a[3], "{:?} overlaps", items[n / 2]);
                    }
                }
            }
        }
    }

    const NORMAL: Layout = Layout { width: WIDTH, height: HEIGHT, scroll: 0, footer: true, shots: false, cut: (0.0, 1.0) };

    #[test]
    fn clip_names_split_into_game_and_time() {
        let read = |name| name_and_time(name, (2027, 1, 1));
        assert_eq!(read("My Game 2027-01-01 08-36-38"), Some(("My Game", "Today  08:36".into())));
        assert_eq!(read("My Game 2026-12-31 08-36-38"), Some(("My Game", "Yesterday  08:36".into())));
        assert_eq!(read("My Game 2026-12-28 08-36-38"), Some(("My Game", "Dec 28, 2026  08:36".into())));
        assert_eq!(read("My Game 2026-12-28 08-36-38 trimmed"), Some(("My Game", "Trimmed  Dec 28".into())));
        assert_eq!(read("My Game 2027-01-01 08-36-38 trimmed (2)"), Some(("My Game", "Trimmed  Today".into())));
        for renamed in ["my best ace", "ace", "a 2026-00-10 08-36-38", "a 2026-13-10 08-36-38", "a b-c-d 1-2-3", ""] {
            assert_eq!(read(renamed), None, "{renamed}");
        }
        assert_eq!(days((2028, 3, 1)) - days((2028, 2, 28)), 2);
        assert_eq!(days((2027, 3, 1)) - days((2027, 2, 28)), 1);
    }

    fn draft() -> Draft {
        let key = |vk| config::hotkey_from(2, vk).unwrap();
        Draft::new(&Config {
            replay_seconds: 60,
            bitrate_mbps: 26,
            fps: 60,
            monitor: String::new(),
            video_size: Some((1920, 1080)),
            stretch: true,
            hevc: false,
            discord_hevc: false,
            mouse: true,
            drive: false,
            pc_sound: true,
            game_only: false,
            pc_volume: 100,
            mic: false,
            mic_muted: false,
            mic_volume: 100,
            mic_device: String::new(),
            output_device: String::new(),
            apart: Apart::No,
            discord_sound: false,
            discord_volume: 100,
            discord_status: false,
            boost: true,
            quality: 0,
            own_volume: 100,
            save_key: key(0x46),
            record_key: key(0x78),
            on_off_key: key(0x77),
            discord_key: key(0x76),
            mic_key: key(0x75),
            shot_key: key(0x7A),
            autostart: false,
            autostart_on: false,
            auto_on_off: false,
            output: "X:\\clips".into(),
            desktop_folder: false,
            window_size: (620, 684),
        })
    }

    #[test]
    fn arrows_go_to_the_nearest_choice_and_stop_at_the_ends() {
        let mut d = draft();
        assert_eq!(d.label(Quality), "Custom");
        d.step(Quality, true);
        assert_eq!((d.config.bitrate_mbps, d.label(Quality)), (28, "High".into()));
        d.step(Quality, false);
        assert_eq!(d.config.bitrate_mbps, 20);
        for _ in 0..5 {
            d.step(Rate, true);
        }
        assert_eq!(d.config.fps, 240);
    }

    #[test]
    fn resolutions_run_from_in_game_to_4k() {
        let mut d = draft();
        d.config.video_size = None;
        let mut names = vec![d.label(Resolution)];
        for _ in 0..6 {
            d.step(Resolution, true);
            names.push(d.label(Resolution));
        }
        assert_eq!(names, ["In-game", "720p", "900p", "1080p", "1440p", "4K", "4K"]);
    }

    #[test]
    fn wide_screens_get_their_own_sizes() {
        assert_eq!(sizes((1568, 1080)), SIZES);
        let names: Vec<_> = sizes((3440, 1440)).into_iter().map(size_name).collect();
        assert_eq!(names, ["In-game", "720p", "900p", "1080p", "1440p", "1080p wide", "1440p wide", "4K"]);
        assert_eq!(sizes((5120, 1440)).len(), 7, "too wide for the encoder at 1440p");
    }

    #[test]
    fn stretch_works_with_every_fixed_size() {
        let mut d = draft();
        d.config.video_size = Some((3840, 2160));
        d.step(Stretch, true);
        assert!(!d.config.stretch);
        d.config.video_size = None;
        d.step(Stretch, true);
        assert!(!d.config.stretch, "not used with In-game");
    }

    #[test]
    fn sliders_stay_in_range() {
        let mut d = draft();
        for (item, range) in [(Length, config::SECONDS), (Bitrate, BITRATES)] {
            let (left, right) = NORMAL.track(item);
            for (x, value) in [(-500, range.start()), (left, range.start()), (right, range.end()), (9999, range.end())] {
                d.slide(item, x, (left, right));
                assert_eq!(if item == Length { d.config.replay_seconds } else { d.config.bitrate_mbps }, *value);
            }
        }
        d.slide(Length, 9999, (0, 100));
        d.step(Length, true);
        assert_eq!(d.label(Length), "20:00");
        let (left, right) = NORMAL.track(Length);
        for x in left..right {
            d.slide(Length, x, (left, right));
            assert_eq!(d.config.replay_seconds % 5, 0);
        }
    }

    #[test]
    fn microphones_start_with_the_windows_default() {
        let mut d = draft();
        d.microphones = vec![("1".into(), "One".into()), ("2".into(), "Two".into())];
        d.step(MicDevice, true);
        assert_eq!(d.label(MicDevice), "Windows default", "the microphone is off");
        d.config.mic = true;
        let names = [true, true, true, false, false, false].map(|up| {
            d.step(MicDevice, up);
            d.label(MicDevice)
        });
        assert_eq!(names, ["One", "Two", "Two", "One", "Windows default", "Windows default"]);
        d.config.mic_device = "gone".into();
        assert_eq!(d.label(MicDevice), "Not plugged in");
        d.step(MicDevice, true);
        assert_eq!(d.label(MicDevice), "One");
    }

    #[test]
    fn pc_sound_goes_from_everything_to_off() {
        let mut d = draft();
        let seen = [true, true, true, true, false, false, false, false].map(|up| {
            d.step(PcSound, up);
            (d.label(PcSound), d.config.pc_sound, d.config.game_only)
        });
        let discord = ("Game + Discord".to_string(), true, true);
        let [all, game, off] = [("Everything".into(), true, false), ("Game only".into(), true, true), ("Off".into(), false, false)];
        assert_eq!(seen, [discord.clone(), game.clone(), off.clone(), off, game, discord, all.clone(), all]);
    }

    #[test]
    fn started_with_windows_it_waits_for_a_game_only_when_games_turn_it_on() {
        let mut d = draft();
        let seen = [Startup, Auto, Auto, Startup].map(|item| {
            d.step(item, true);
            (d.config.autostart, d.config.autostart_on)
        });
        assert_eq!((seen[0], seen[1], seen[2], seen[3].0), ((true, true), (true, false), (true, true), false));
    }

    #[test]
    fn pc_volume_needs_the_sound_of_the_pc() {
        let mut d = draft();
        d.config.pc_sound = false;
        d.slide(PcVolume, 0, (0, 100));
        assert_eq!(d.label(PcVolume), "100%", "nothing is recorded");
        d.config.pc_sound = true;
        d.slide(PcVolume, 9999, (0, 100));
        assert_eq!(d.label(PcVolume), "200%");
    }

    #[test]
    fn every_choice_of_a_list_can_be_picked() {
        let mut d = draft();
        for item in [Quality, Resolution, Storage, DiscordFormat, PcSound, Rate, MicFile, Monitor] {
            for (id, name) in d.choices(item).0.into_iter().filter(|c| c.0 != CUSTOM) {
                d.choose(item, &id);
                assert_eq!((d.label(item), d.choices(item).1), (name, id));
            }
        }
        d.choose(Quality, "Constant");
        assert_eq!((d.config.quality, d.config.bitrate_mbps), (23, 50), "the bit rate stays as the limit");
        d.choose(Quality, "High");
        assert_eq!((d.config.quality, d.config.bitrate_mbps), (0, 28));
        d.config.bitrate_mbps = 33;
        assert_eq!(d.choices(Quality).1, "Custom", "nothing is marked");
        d.config.video_size = Some((1440, 1080));
        assert_eq!((d.label(Resolution).as_str(), d.choices(Resolution).1.as_str()), ("1440 x 1080", CUSTOM));
    }

    #[test]
    fn an_open_clip_keeps_its_other_files() {
        use std::os::windows::fs::OpenOptionsExt;
        let files = ["clip", "copy", "missing"].map(|n| std::env::temp_dir().join(format!("aurora-delete-{}-{n}", std::process::id())));
        for file in &files[..2] {
            std::fs::write(file, "x").unwrap();
        }
        let open = std::fs::OpenOptions::new().read(true).share_mode(0).open(&files[0]).unwrap();
        assert!(delete(&files).is_err());
        assert!(files[1].exists());
        drop(open);
        delete(&files).unwrap();
        assert!(files.iter().all(|f| !f.exists()));
    }

    #[test]
    fn lists_start_with_the_one_chosen_in_windows() {
        let mut d = draft();
        d.monitors = vec![("1".into(), "One".into())];
        assert_eq!(d.choices(Monitor).0, [("", "Whole screen"), (GAME, "Only my game")].map(|(id, name)| (id.into(), name.into())));
        d.step(Monitor, true);
        d.step(Monitor, true);
        assert_eq!(d.label(Monitor), "Only my game");
        d.step(Monitor, false);
        d.monitors.push(("2".into(), "Two".into()));
        let (all, current) = d.choices(Monitor);
        assert_eq!(all, [("", "Main monitor"), (ACTIVE, "Monitor I'm playing on"), (GAME, "Only my game"), ("1", "One"), ("2", "Two")].map(|(id, name)| (id.into(), name.into())));
        assert_eq!(current, "");
        d.open = vec![("cs2".into(), "Counter-Strike 2".into()), ("mc".into(), "Minecraft 1.21".into())];
        d.choose(Monitor, "game:mc/Minecraft 1.20");
        assert_eq!(config::chosen(&d.config.monitor), Some(("mc", "Minecraft 1.20")));
        assert_eq!(d.choices(Monitor).0[3..].iter().map(|c| c.1.as_str()).collect::<Vec<_>>(), ["Minecraft 1.20", "Counter-Strike 2", "One", "Two"]);
        assert_eq!(d.label(Monitor), "Minecraft 1.20");
        d.choose(Monitor, "1");
        assert_eq!((d.label(Monitor), d.label(MicDevice)), ("One".into(), "Windows default".into()));
        assert_eq!(d.choices(MicDevice).0.len(), 1);
        d.outputs = vec![("3".into(), "Headset".into())];
        d.choose(PcDevice, "3");
        assert_eq!((d.label(PcDevice), d.config.mic_device.as_str()), ("Headset".into(), ""));
        assert_eq!(d.choices(Rate).1, "60");
        d.choose(Rate, "50");
        assert_eq!((d.config.fps, d.label(Rate)), (50, "50 FPS".into()));
    }

    #[test]
    fn microphone_volume_needs_the_microphone_on() {
        let mut d = draft();
        d.slide(MicVolume, 9999, (0, 100));
        assert_eq!(d.label(MicVolume), "100%");
        d.step(Mic, true);
        d.slide(MicVolume, 9999, (0, 100));
        d.step(MicVolume, true);
        assert_eq!(d.label(MicVolume), "300%");
        d.slide(MicVolume, 0, (0, 100));
        assert_eq!(d.label(MicVolume), "0%");
        d.slide(OwnVolume, 52, (0, 100));
        assert_eq!(d.label(OwnVolume), "50%");
        d.slide(OwnVolume, 0, (0, 100));
        assert_eq!(d.label(OwnVolume), "Off");
    }

    #[test]
    fn controls_do_not_overlap() {
        for (width, height) in [MIN, (WIDTH, HEIGHT), (1100, 900), (1600, 900), (2560, 1400)] {
            let at = Layout { width, height, ..NORMAL };
            let mut items: Vec<_> = ITEMS.iter().map(|(i, p, _)| (*i, *p, at.area(*i))).collect();
            // The icons are on top of their own card, so the cards are checked apart.
            items.extend((0..6).flat_map(|n| [Trim(n), ForDiscord(n), Delete(n), DeleteCopy(n)]).map(|i| (i, ALL + 1, at.area(i))));
            items.extend((0..6).map(|n| (Play(n), ALL + 2, at.area(Play(n)))));
            for (n, (a, page, [l, t, r, b])) in items.iter().enumerate() {
                assert!(*l >= 0 && *t >= 0 && l < r && t < b && *r <= width && (*page > ALL || *b <= height), "{a:?}");
                for (c, page2, [l2, t2, r2, b2]) in &items[n + 1..] {
                    let apart = page != page2 && (*page != ALL && *page2 != ALL || *page2 > ALL);
                    assert!(apart || r <= l2 || r2 <= l || b <= t2 || b2 <= t, "{a:?} overlaps {c:?} at {width}x{height}");
                }
            }
            for (i, page, [l, t, r, b]) in items.iter().filter(|i| i.1 < ALL && !matches!(i.0, Folder | Games)) {
                let inside = PAGES[*page].1.iter().any(|(_, rows)| rows.windows(2).any(|w| w[0] < *t && *b < w[1]));
                assert!(inside && *l >= LEFT + INSET && *r <= at.right() - INSET, "{i:?} is not in a row");
            }
            // The ends of a clip stay apart, also when they are at the same place.
            let trimming = Layout { cut: (0.5, 0.5), footer: false, ..at };
            let areas = [TrimStart, TrimStop, TrimBack, TrimSave].map(|i| trimming.area(i));
            assert!(areas[0][2] <= areas[1][0] && areas[2][2] <= areas[3][0] && areas[1][3] <= areas[2][1]);
            assert!(trimming.trim_box()[3] > 200 && areas[3][3] <= trimming.bottom());
            // What can be done with chosen clips fits under them, and Select above them.
            let areas = [SelectAll, SelectStop, DeleteSelected].map(|i| at.area(i));
            assert!(areas[0][0] >= LEFT + 80 && areas[0][2] <= areas[1][0] && areas[1][2] <= areas[2][0] && areas[2][3] <= height && areas[0][1] >= at.bottom());
            assert!(at.area(Select)[1] >= HEADER_HEIGHT - 4 && at.area(Select)[3] <= at.card(0)[1]);
            // On the page with screenshots the list of games starts after the longer name.
            let (games, folder) = (Layout { shots: true, ..at }.area(Games), at.area(Folder));
            assert!(games[0] >= LEFT + 105 && games[0] + 40 < games[2] && games[2] <= folder[0]);
            // The last clip can be scrolled into view.
            let end = Layout { scroll: at.max_scroll(50), ..at };
            assert!(end.card(49)[3] <= end.bottom());
        }
    }
