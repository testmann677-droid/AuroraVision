impl Form {
    fn layout(&self) -> Layout {
        // Rounded up, because sizes in pixels are rounded down.
        let unscaled = |n: i32| (n * 96 + self.dpi.get() - 1) / self.dpi.get();
        let (width, height) = self.size.get();
        let footer = self.trim.borrow().is_none() && (self.changed() || !self.error.borrow().is_empty() || self.chosen.borrow().is_some());
        let cut = self.trim.borrow().as_ref().map_or((0.0, 1.0), |t| {
            let v = t.view.lock().unwrap();
            if v.length == 0 { (0.0, 1.0) } else { (v.start as f32 / v.length as f32, v.stop as f32 / v.length as f32) }
        });
        Layout { width: unscaled(width), height: unscaled(height), scroll: self.scroll.get(), footer, shots: self.page.get() == SCREENSHOTS, cut }
    }

    /// Whether there is something to save.
    fn changed(&self) -> bool {
        self.draft.borrow().config != *self.original.borrow()
    }

    /// The controls that can be used now.
    fn items(&self) -> Vec<(Item, [i32; 4])> {
        let (at, page) = (self.layout(), self.page.get());
        // Screenshots have the same controls as clips.
        let page = if self.trim.borrow().is_some() { ALL } else if at.shots { CLIPS } else { page };
        let choosing = self.chosen.borrow().is_some();
        let trimming = self.trim.borrow().is_some();
        let fixed = ITEMS.iter().filter(|(i, p, _)| (*p == page || *p == ALL) && (self.changed() || !matches!(i, Save | Cancel)) && !(trimming && matches!(i, Save | Cancel)) && (*i != Games || self.can_filter() && !choosing) && !(choosing && matches!(i, Save | Cancel)));
        let mut items: Vec<_> = fixed.map(|(i, ..)| (*i, at.area(*i))).collect();
        if page == ALL {
            items.extend([TrimPlay, TrimStart, TrimStop, TrimBack, TrimSave].map(|i| (i, at.area(i))));
        }
        if page == CLIPS && choosing {
            items.extend((0..self.clips.borrow().len()).map(Play).chain([SelectAll, SelectStop, DeleteSelected]).map(|i| (i, at.area(i))));
        } else if page == CLIPS {
            if !self.clips.borrow().is_empty() {
                items.push((Select, at.area(Select)));
            }
            for n in 0..self.clips.borrow().len() {
                items.extend([Play(n), Trim(n), ForDiscord(n), Delete(n)].into_iter().filter(|i| !at.shots || *i != Trim(n)).map(|i| (i, at.area(i))));
                if self.copies.borrow().get(n) == Some(&true) {
                    items.push((DeleteCopy(n), at.area(DeleteCopy(n))));
                }
            }
        }
        items
    }

    /// With one game there is nothing to choose.
    /// Whether the page shows clips or screenshots.
    fn gallery(&self) -> bool {
        matches!(self.page.get(), CLIPS | SCREENSHOTS)
    }

    fn can_filter(&self) -> bool {
        self.games.borrow().len() > 1
    }

    fn hit(&self, (x, y): (i32, i32)) -> Option<(Item, [i32; 4])> {
        let clips = HEADER_HEIGHT..self.layout().bottom();
        // The last one, because the icons are on top of their card.
        self.items().into_iter().rfind(|(i, [l, t, r, b])| {
            (*l..*r).contains(&x) && (*t..*b).contains(&y) && (!matches!(i, Select | Play(_) | Trim(_) | ForDiscord(_) | Delete(_) | DeleteCopy(_)) || clips.contains(&y))
        })
    }

    /// The setting whose name is there.
    fn name_at(&self, (x, y): (i32, i32)) -> Option<Item> {
        let (at, page) = (self.layout(), self.page.get());
        // Help is the only page with explanations.
        if page != HELP || self.trim.borrow().is_some() || self.chosen.borrow().is_some() {
            return None;
        }
        ITEMS.iter().filter(|(i, p, _)| *p == page && about(*i).is_some()).map(|i| i.0).find(|i| {
            let [l, t, r, b] = at.name_area(*i);
            (l..r).contains(&x) && (t..b).contains(&y)
        })
    }

    /// Hides the explanation, and shows the one of `item` if the mouse stays there.
    fn rest_on(&self, item: Option<Item>) {
        if self.resting.get().0 == item {
            return;
        }
        if self.resting.replace((item, false)).1 {
            self.redraw();
        }
        unsafe {
            if item.is_some() {
                SetTimer(Some(self.window), 1, 450, None);
            } else {
                let _ = KillTimer(Some(self.window), 1);
            }
        }
    }

    fn look_for_sound_devices(&self) {
        let mut draft = self.draft.borrow_mut();
        (draft.microphones, draft.outputs) = (crate::audio::microphones(), crate::audio::outputs());
    }

    fn look_for_monitors(&self) {
        self.draft.borrow_mut().monitors = crate::screens::all().into_iter().map(|s| (s.id, s.name)).collect();
        self.look_for_hdr();
    }

    fn look_for_hdr(&self) {
        self.hdr.set(screens::is_hdr(&self.draft.borrow().config.monitor));
    }

    /// Lets the user pick from a list under it.
    fn choose(&self, item: Item) {
        match item {
            Monitor => {
                self.look_for_monitors();
                // So the list fits on the screen.
                self.draft.borrow_mut().open = crate::game::open().into_iter().take(10).collect();
            }
            MicDevice | PcDevice => self.look_for_sound_devices(),
            _ => {}
        }
        let (all, current) = self.draft.borrow().choices(item);
        if let Some(n) = self.pick(item, &all, &current) {
            if item == Resolution && all[n].0 == CUSTOM {
                self.typed.replace(Some(String::new()));
                return self.focus.set(Some(item));
            }
            self.draft.borrow_mut().choose(item, &all[n].0);
            if item == Monitor {
                self.look_for_hdr();
            }
        }
    }

    /// Shows a list of ids and names under an item. Returns which one was clicked.
    fn pick(&self, item: Item, all: &[(String, String)], current: &str) -> Option<usize> {
        let [l, t, r, b] = self.layout().area(item).map(|n| n * self.dpi.get() / 96);
        let mut corner = POINT { x: l, y: t };
        let _ = unsafe { ClientToScreen(self.window, &mut corner) };
        let under = RECT { left: corner.x, top: corner.y, right: corner.x + r - l, bottom: corner.y + b - t + 3 * self.dpi.get() / 96 };
        let mark = |id: &str| if id == current { "\u{2713}" } else { "" }.to_string();
        let entries: Vec<_> = all.iter().enumerate().map(|(n, (id, name))| (n + 1, name.clone(), mark(id))).collect();
        // Messages of this window go on meanwhile, so nothing may be borrowed here.
        let picked = crate::menu::show(&entries, Some(under)).unwrap_or_else(|| crate::windows_menu(self.window, &entries));
        picked.checked_sub(1)
    }

    fn choose_game(&self) {
        // The newest ones, so the list fits on the screen.
        let games: Vec<_> = self.games.borrow().iter().take(18).cloned().collect();
        let all: Vec<_> = std::iter::once((String::new(), "All games".to_string())).chain(games.into_iter().map(|g| (g.clone(), g))).collect();
        let current = self.game.borrow().clone();
        if let Some(n) = self.pick(Games, &all, &current) {
            self.game.replace(all[n].0.clone());
            self.scroll.set(0);
            self.look_for_clips();
        }
    }

    fn look_for_others(&self) {
        let found = others::look();
        // An app that was just opened is asked to close first, too.
        let before = self.others.replace(found.clone());
        let nothing_new = matches!((&before, &found), (Others::Apps(old), Others::Apps(now)) if now.iter().all(|a| old.contains(a)));
        if !nothing_new && self.closing.replace(Closing::No) != Closing::No {
            self.error.borrow_mut().clear();
        }
    }

    /// Asks other recorders to close.
    fn close_others(&self) {
        match (&*self.others.borrow(), self.closing.get()) {
            (Others::Apps(apps), Closing::No) => {
                others::close(apps);
                self.closing.set(Closing::Asked);
            }
            (Others::Apps(apps), Closing::ObsStays) => {
                others::end(apps);
                self.closing.set(Closing::ObsEnded);
            }
            (Others::Xbox, _) => return crate::open("ms-settings:gaming-gamedvr".as_ref()),
            (Others::Nvidia, _) => {
                *self.error.borrow_mut() = "Only NVIDIA's own menu can turn off Instant Replay. Press Alt+Z.".into();
                return;
            }
            _ => return,
        }
        self.error.borrow_mut().clear();
        unsafe { SetTimer(Some(self.window), CLOSED, 2500, None) };
    }

    /// Looks whether they closed, and ends those that only hid.
    fn others_closed(&self) {
        self.look_for_others();
        let Others::Apps(apps) = self.others.borrow().clone() else { return };
        let hidden: Vec<_> = apps.iter().copied().filter(|a| *a != "OBS").collect();
        let (next, error) = match self.closing.get() {
            Closing::Asked if !hidden.is_empty() => {
                others::end(&hidden);
                self.closing.set(Closing::Ended);
                unsafe { SetTimer(Some(self.window), CLOSED, 1000, None) };
                return;
            }
            Closing::Asked | Closing::Ended if hidden.is_empty() => (Closing::ObsStays, "OBS is still open. Quitting it can break a recording."),
            Closing::Ended | Closing::ObsEnded => (Closing::No, "Could not close it. Please close it yourself."),
            _ => return,
        };
        self.closing.set(next);
        *self.error.borrow_mut() = error.into();
    }

    fn look_for_copies(&self) {
        self.copies.replace(self.clips.borrow().iter().map(|c| !is_shot(c) && crate::small::copy_name(c).exists()).collect());
    }

    fn look_for_clips(&self) {
        let output = self.original.borrow().output.clone();
        let all = if self.page.get() == SCREENSHOTS { crate::small::screenshots(&output) } else { crate::small::clips(&output) };
        let mut games: Vec<String> = Vec::new();
        for game in all.iter().filter_map(|c| game_of(&c.0, &output)) {
            if !games.contains(&game) {
                games.push(game);
            }
        }
        let mut game = self.game.borrow_mut();
        // Its last clip may be gone.
        if !games.contains(&game) {
            game.clear();
        }
        let shown = all.into_iter().filter(|c| game.is_empty() || game_of(&c.0, &output).as_ref() == Some(&*game));
        let (clips, sizes) = shown.unzip();
        drop(game);
        self.clips.replace(clips);
        self.clip_sizes.replace(sizes);
        self.games.replace(games);
        self.look_for_copies();
        // The list may have moved.
        self.deleting.set(None);
        self.scroll_to(self.scroll.get());
    }

    fn scroll_to(&self, scroll: i32) {
        if !self.gallery() {
            return;
        }
        let at = self.layout();
        let clips = self.clips.borrow();
        self.scroll.set(scroll.clamp(0, at.max_scroll(clips.len())));
        let at = self.layout();
        // One row more at both sides, so scrolling shows them right away.
        let near = -at.card_size().1..at.bottom() + at.card_size().1;
        let near: Vec<_> = clips.iter().enumerate().filter(|(n, _)| near.contains(&at.card(*n)[1])).map(|(_, c)| c.clone()).collect();
        self.make_pictures(&near);
        self.redraw();
    }

    /// Makes the missing pictures on a thread of its own, because a sleeping drive takes seconds to wake up.
    fn make_pictures(&self, clips: &[PathBuf]) {
        let mut pictures = self.pictures.lock().unwrap();
        pictures.retain(|p| clips.contains(&p.0));
        let missing: Vec<_> = clips.iter().filter(|c| !pictures.iter().any(|p| p.0 == **c)).cloned().collect();
        if missing.is_empty() {
            return;
        }
        pictures.extend(missing.iter().map(|c| (c.clone(), None)));
        let (pictures, window, dpi) = (self.pictures.clone(), self.window.0 as usize, self.dpi.get());
        std::thread::spawn(move || unsafe {
            let ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            for clip in missing {
                // Only this thread is left when the window has closed.
                if Arc::strong_count(&pictures) == 1 {
                    break;
                }
                let made = picture(&clip, dpi);
                let mut pictures = pictures.lock().unwrap();
                match made {
                    Ok(made) => {
                        if let Some(p) = pictures.iter_mut().find(|p| p.0 == clip) {
                            p.1 = Some(made);
                        }
                    }
                    // Tried again the next time, since a clip may still be being written.
                    Err(_) => pictures.retain(|p| p.0 != clip),
                }
                drop(pictures);
                let _ = InvalidateRect(Some(HWND(window as _)), None, false);
            }
            if ready {
                CoUninitialize();
            }
        });
    }

    /// Looks for a new version, or downloads the one that was found. On a thread, because it takes seconds.
    fn update(&self) {
        let mut news = self.news.lock().unwrap();
        let release = match &news.0 {
            News::Unknown => None,
            // The app starts again after an update.
            News::Ready(_) if self.changed() => {
                news.1 = "Save or cancel your changes first.".into();
                return;
            }
            News::Ready(r) => Some(r.clone()),
            _ => return,
        };
        *news = (if release.is_some() { News::Fetching } else { News::Looking }, String::new());
        let (news, window) = (self.news.clone(), self.window.0 as usize);
        std::thread::spawn(move || {
            let window = Some(HWND(window as _));
            let result = match &release {
                None => update::look().map(|found| found.map_or(News::Newest, News::Ready)),
                Some(r) => update::fetch(r).map(|()| News::Fetching),
            };
            let fetched = release.is_some() && result.is_ok();
            *news.lock().unwrap() = result.map_or_else(
                |e| {
                    crate::log(&format!("Update: {e}"));
                    let what = if release.is_some() { "update. Try again, or get it from the GitHub page." } else { "check. Is the internet working?" };
                    (release.map_or(News::Unknown, News::Ready), format!("Could not {what}"))
                },
                |news| (news, String::new()),
            );
            unsafe {
                if fetched {
                    let _ = PostMessageW(window, WM_FETCHED, WPARAM(0), LPARAM(0));
                }
                let _ = InvalidateRect(window, None, false);
            }
        });
    }

    /// Puts the downloaded version in place and starts it.
    fn install(&self) {
        match update::install() {
            Ok(()) => crate::restart_updated(),
            Err(e) => {
                crate::log(&format!("Update: {e}"));
                *self.news.lock().unwrap() = (News::Unknown, "Could not replace AuroraVision.exe in its folder.".into());
                self.redraw();
            }
        }
    }

    /// Runs the short page and hover motion. Stops when it is done, so nothing runs while idle.
    fn start_anim(&self) {
        unsafe { SetTimer(Some(self.window), ANIM, 16, None) };
    }

    fn anim_tick(&self) {
        self.fade.set((self.fade.get() + 0.16).min(1.0));
        self.hover_mix.set((self.hover_mix.get() + 0.16).min(1.0));
        if self.fade.get() >= 1.0 && self.hover_mix.get() >= 1.0 {
            self.toggled.set(None);
            let _ = unsafe { KillTimer(Some(self.window), ANIM) };
        }
        self.redraw();
    }

    fn redraw(&self) {
        let _ = unsafe { InvalidateRect(Some(self.window), None, false) };
    }

    /// Only how far the clip was played, because the whole window takes too long to do that often.
    fn redraw_played(&self) {
        self.cover();
        let [l, _, r, b] = self.layout().trim_box();
        let [left, top, right, bottom] = [l, b + 40, r, b + 68].map(|n| n * self.dpi.get() / 96);
        let _ = unsafe { InvalidateRect(Some(self.window), Some(&RECT { left, top, right, bottom }), false) };
    }

    /// Puts the clip that is played where its picture is.
    fn cover(&self) {
        let area = self.layout().trim_box().map(|n| n * self.dpi.get() / 96);
        if let Some(t) = &mut *self.trim.borrow_mut() {
            t.cover(self.window, area, 7 * self.dpi.get() / 96);
        }
    }

    fn paint(&self) {
        unsafe {
            let mut paint = PAINTSTRUCT::default();
            let screen = BeginPaint(self.window, &mut paint);
            let area = paint.rcPaint;
            let (wide, high) = (area.right - area.left, area.bottom - area.top);
            // Drawn off screen first, so it does not flicker.
            let (width, height) = self.size.get();
            let dc = CreateCompatibleDC(Some(screen));
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut pixels = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut pixels, None, 0) else {
                let _ = DeleteDC(dc);
                let _ = EndPaint(self.window, &paint);
                return;
            };
            let old = SelectObject(dc, bitmap.into());
            SetBkMode(dc, TRANSPARENT);
            let old_font = SelectObject(dc, self.fonts.get()[0].into());
            IntersectClipRect(dc, area.left, area.top, area.right, area.bottom);
            let mut graphics = std::ptr::null_mut();
            GdipCreateFromHDC(dc, &mut graphics);
            GdipSetClipRectI(graphics, area.left, area.top, wide, high, CombineModeReplace);
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
            GdipSetInterpolationMode(graphics, InterpolationModeHighQualityBicubic);
            Painter { form: self, at: self.layout(), dc, graphics }.paint();
            GdipDeleteGraphics(graphics);
            if self.glass {
                let _ = GdiFlush();
                let (pictures, radius) = (self.picture_areas(), 7 * self.dpi.get() / 96);
                let pixels = std::slice::from_raw_parts_mut(pixels as *mut u32, (width * height) as usize);
                crate::glass::soften(pixels, width as usize, &area, |y| {
                    let here: Vec<_> = pictures.iter().filter(|(rows, _)| rows.contains(&y)).map(|(_, p)| *p).collect();
                    move |x| here.iter().any(|p| (p.left..p.right).contains(&x) && inside(p, radius, x, y))
                });
                crate::glass::mask_round(pixels, width as usize, height as usize, WINDOW_RADIUS * self.dpi.get() / 96);
            }
            let _ = BitBlt(screen, area.left, area.top, wide, high, Some(dc), area.left, area.top, SRCCOPY);
            SelectObject(dc, old_font);
            SelectObject(dc, old);
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(dc);
            let _ = EndPaint(self.window, &paint);
        }
    }

    /// Where pictures of clips are in pixels, with the rows that are visible. Their dark parts must not let the blur through.
    fn picture_areas(&self) -> Vec<(std::ops::Range<i32>, RECT)> {
        if !self.gallery() {
            return Vec::new();
        }
        let at = self.layout();
        let px = |n: i32| n * self.dpi.get() / 96;
        if self.trim.borrow().is_some() {
            let [l, t, r, b] = at.trim_box().map(px);
            return vec![(t..b, RECT { left: l, top: t, right: r, bottom: b })];
        }
        let cards = (0..self.clips.borrow().len()).map(|n| at.card(n));
        let areas = cards.map(|[l, t, r, b]| {
            let bottom = b - CAPTION;
            (px(t.max(HEADER_HEIGHT))..px(bottom.min(at.bottom())), RECT { left: px(l), top: px(t), right: px(r), bottom: px(bottom) })
        });
        areas.filter(|a| !a.0.is_empty()).collect()
    }

    /// Mouse position in unscaled units.
    fn point(&self, lparam: LPARAM) -> (i32, i32) {
        let (x, y) = (lparam.0 as i16 as i32, (lparam.0 >> 16) as i16 as i32);
        (x * 96 / self.dpi.get(), y * 96 / self.dpi.get())
    }

    fn mouse_down(&self, (x, y): (i32, i32)) {
        self.keyboard.set(false);
        self.rest_on(None);
        self.listening.set(None);
        // What is under the mouse now, because an error or Save may appear.
        let hit = self.hit((x, y));
        if !self.finish_typing() {
            return self.redraw();
        }
        self.focus.set(hit.map(|h| h.0));
        self.redraw();
        if hit.is_none() {
            self.sure.set(false);
            self.deleting.set(None);
        }
        match hit {
            Some((item @ (Length | Bitrate | MicVolume | PcVolume | DiscordVolume | OwnVolume), _)) => {
                self.dragging.set(Some(item));
                let track = self.layout().track(item);
                self.draft.borrow_mut().slide(item, x, track);
                unsafe { SetCapture(self.window) };
            }
            // It moves only when the mouse does.
            Some((item @ (TrimStart | TrimStop), [l, _, r, _])) => {
                self.grab.set(x - if item == TrimStart { r } else { l });
                self.dragging.set(Some(item));
                unsafe { SetCapture(self.window) };
            }
            Some((item, _)) => self.press(item),
            None => {}
        }
    }

    /// Moves an end of the clip that is being trimmed.
    fn move_end(&self, item: Item, to: impl Fn(&trim::View) -> i64) {
        if let Some(t) = &mut *self.trim.borrow_mut() {
            let time = to(&t.view.lock().unwrap());
            t.go(if item == TrimStart { End::Start } else { End::Stop }, time);
        }
    }

    fn mouse_move(&self, (x, y): (i32, i32)) {
        if let Some(item @ (TrimStart | TrimStop)) = self.dragging.get() {
            let (l, r) = (self.layout().cut_at(0.0), self.layout().cut_at(1.0));
            if let Some(t) = &*self.trim.borrow() {
                t.view.lock().unwrap().held = true;
            }
            self.move_end(item, |v| (x - self.grab.get() - l) as i64 * v.length / (r - l) as i64);
            return self.redraw();
        }
        if let Some(item) = self.dragging.get() {
            let track = self.layout().track(item);
            self.draft.borrow_mut().slide(item, x, track);
            return self.redraw();
        }
        let hover = self.hit((x, y)).map(|h| h.0);
        if self.hover.replace(hover) != hover {
            if self.gallery() {
                // One may have been finished meanwhile.
                self.look_for_copies();
            }
            // Ease the new hover in, unless a switch is still sliding.
            if self.toggled.get().is_none_or(|(item, _)| Some(item) != hover) {
                self.toggled.set(None);
                self.fade.set(1.0);
                self.hover_mix.set(0.0);
                self.start_anim();
            }
            self.redraw();
        }
        self.rest_on(self.name_at((x, y)));
        // Asks for WM_MOUSELEAVE.
        let mut track = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.window, dwHoverTime: 0 };
        let _ = unsafe { TrackMouseEvent(&mut track) };
    }

    fn mouse_up(&self) {
        if let Some(item) = self.dragging.take() {
            let _ = unsafe { ReleaseCapture() };
            if let Some(t) = &mut *self.trim.borrow_mut() {
                t.let_go();
            }
            if item == OwnVolume {
                // Lets the user hear how loud it is now.
                let volume = self.draft.borrow().config.own_volume;
                std::thread::spawn(move || crate::sound::play(crate::sound::SAVED, volume));
            }
        }
    }

    fn press(&self, item: Item) {
        // Anything but the same clip's bin is a no.
        let (deleting, sure) = (self.deleting.take(), self.sure.take());
        match item {
            Select => {
                self.error.borrow_mut().clear();
                self.chosen.replace(Some(Vec::new()));
                self.focus.set(None);
                self.hover.set(None);
            }
            SelectAll => {
                let clips = self.clips.borrow();
                if let Some(chosen) = &mut *self.chosen.borrow_mut() {
                    *chosen = if chosen.len() < clips.len() { clips.clone() } else { Vec::new() };
                }
            }
            SelectStop => self.stop_choosing(),
            DeleteSelected if sure => {
                let chosen = self.chosen.take().unwrap_or_default();
                // One that is open doesn't keep the others.
                let kept = chosen.iter().filter(|c| delete(&files_of(c)).is_err()).count();
                if kept > 0 {
                    *self.error.borrow_mut() = format!("Could not delete {kept} of {}. Close them in other apps and try again.", chosen.len());
                }
                self.stop_choosing();
                self.look_for_clips();
            }
            DeleteSelected => self.sure.set(self.chosen.borrow().as_ref().is_some_and(|c| !c.is_empty())),
            Play(n) if self.chosen.borrow().is_some() => {
                let clip = self.clips.borrow()[n].clone();
                if let Some(chosen) = &mut *self.chosen.borrow_mut() {
                    match chosen.iter().position(|c| *c == clip) {
                        Some(at) => drop(chosen.remove(at)),
                        None => chosen.push(clip),
                    }
                }
            }
            Delete(n) if deleting == Some(n) => {
                let clip = self.clips.borrow()[n].clone();
                *self.error.borrow_mut() = delete(&files_of(&clip)).err().unwrap_or_default();
                self.look_for_clips();
                self.focus.set(None);
            }
            Delete(n) => self.deleting.set(Some(n)),
            // No need to ask, because another one can be made.
            DeleteCopy(n) => {
                let copy = crate::small::copy_name(&self.clips.borrow()[n]);
                *self.error.borrow_mut() = delete(&[copy]).err().unwrap_or_default();
                self.look_for_copies();
                self.hover.set(None);
                self.focus.set(None);
            }
            Minimize => {
                let _ = unsafe { ShowWindow(self.window, SW_MINIMIZE) };
            }
            Maximize => {
                let to = if unsafe { IsZoomed(self.window) }.as_bool() { SW_RESTORE } else { SW_MAXIMIZE };
                let _ = unsafe { ShowWindow(self.window, to) };
                // The button moved away from the mouse.
                self.hover.set(None);
            }
            Close => self.close(),
            // Back to what is saved. The window stays open, like after saving.
            Cancel => {
                self.draft.borrow_mut().config = self.original.borrow().clone();
                self.error.borrow_mut().clear();
                self.news.lock().unwrap().1.clear();
                // The button is gone now.
                self.focus.set(None);
                self.hover.set(None);
            }
            Save => self.save(),
            Trim(n) => {
                let clip = self.clips.borrow()[n].clone();
                let [l, t, r, b] = self.layout().trim_box().map(|n| n * self.dpi.get() / 96);
                self.trim.replace(Some(Trimmer::new(clip, self.window, [r - l, b - t])));
                self.focus.set(None);
                self.hover.set(None);
            }
            TrimPlay => {
                if let Some(t) = &mut *self.trim.borrow_mut() {
                    t.play();
                }
            }
            TrimBack => self.stop_trimming(),
            TrimSave => {
                let wanted = self.trim.borrow().as_ref().and_then(|t| {
                    let v = t.view.lock().unwrap();
                    (v.start > 0 || v.stop < v.length).then(|| [v.start.to_string(), v.stop.to_string(), t.clip.display().to_string()])
                });
                if let Some([start, stop, clip]) = wanted {
                    *self.error.borrow_mut() = crate::start_again(&["trim", &start, &stop, &clip]).err().unwrap_or_default();
                    self.stop_trimming();
                }
            }
            Page(n) => {
                self.stop_trimming();
                self.stop_choosing();
                if self.page.get() != n {
                    self.fade.set(0.0);
                    self.hover_mix.set(1.0);
                    self.start_anim();
                }
                self.page.set(n);
                if n == RECORDING {
                    self.look_for_monitors();
                }
                if n == SOUND {
                    self.look_for_sound_devices();
                }
                if n == APP {
                    self.look_for_others();
                }
                if self.gallery() {
                    self.scroll.set(0);
                    self.look_for_clips();
                }
            }
            Play(n) => {
                let clip = self.clips.borrow()[n].clone();
                crate::open(&clip);
            }
            ForDiscord(n) => {
                let clip = self.clips.borrow()[n].display().to_string();
                if let Err(e) = crate::start_again(&["small", &clip]) {
                    *self.error.borrow_mut() = e;
                }
            }
            Folder => {
                let folder = self.original.borrow().output.clone();
                let _ = std::fs::create_dir_all(&folder);
                crate::open(&folder);
            }
            Browse => {
                let current = self.draft.borrow().config.output.clone();
                // An error here also means the user pressed Cancel.
                if let Ok(folder) = pick_folder(self.window, &current) {
                    self.draft.borrow_mut().config.output = folder;
                }
            }
            SaveKey | RecordKey | OnOffKey | DiscordKey | MicKey | ShotKey => {
                self.error.borrow_mut().clear();
                self.listening.set(Some(item));
            }
            MicDevice if !self.draft.borrow().config.mic => {}
            PcDevice if !self.draft.borrow().config.pc_sound => {}
            MicFile if !self.draft.borrow().config.mic => {}
            Quality | Resolution | Rate | Monitor | Storage | DiscordFormat | PcSound | MicDevice | PcDevice | MicFile => self.choose(item),
            Games => self.choose_game(),
            Recorders => self.close_others(),
            Update => self.update(),
            Report => crate::report::open_page(),
            Log => crate::report::show_log(),
            Discord => crate::open("https://github.com/testmann677-droid/AuroraVision".as_ref()),
            Donate => crate::open("https://github.com/testmann677-droid/AuroraVision/blob/main/LICENSE".as_ref()),
            Hevc => {
                self.draft.borrow_mut().step(item, true);
                let missing = self.draft.borrow().config.hevc && !crate::encoder::opens_hevc();
                *self.error.borrow_mut() = if missing { "Windows can't open HEVC on this PC. First get HEVC Video Extensions from the Microsoft Store.".into() } else { String::new() };
            }
            _ => {
                let before = self.draft.borrow().config.clone();
                self.draft.borrow_mut().step(item, true);
                let after = self.draft.borrow().config.clone();
                if before != after && matches!(item, Stretch | Hevc | Mouse | Mic | DesktopFolder | Startup | Auto | Status | Boost) {
                    let on = match item {
                        Stretch => after.stretch,
                        Hevc => after.hevc,
                        Mouse => after.mouse,
                        Mic => after.mic,
                        DesktopFolder => after.desktop_folder,
                        Startup => after.autostart,
                        Auto => after.auto_on_off,
                        Status => after.discord_status,
                        _ => after.boost,
                    };
                    self.toggled.set(Some((item, on)));
                    self.fade.set(1.0);
                    self.hover_mix.set(0.0);
                    self.start_anim();
                }
            }
        }
        self.redraw();
    }

    fn stop_choosing(&self) {
        if self.gallery() {
            self.chosen.replace(None);
            self.focus.set(None);
            self.hover.set(None);
            // The bar at the bottom is gone, so the list may end earlier.
            self.scroll_to(self.scroll.get());
        }
    }

    /// Back to the list. The memory for its pictures is given back.
    fn stop_trimming(&self) {
        if self.trim.take().is_some() {
            self.focus.set(None);
            self.hover.set(None);
            self.look_for_clips();
        }
    }

    /// Takes over the size that is being typed. False when it can't be used.
    fn finish_typing(&self) -> bool {
        let Some(text) = self.typed.borrow().clone() else { return true };
        self.error.borrow_mut().clear();
        if !text.is_empty() {
            let Ok(size) = config::parse_size(&text) else {
                *self.error.borrow_mut() = "Type a width and height like 1440x1080: even numbers from 256 to 4096.".into();
                return false;
            };
            self.draft.borrow_mut().config.video_size = size;
        }
        self.typed.replace(None);
        true
    }

    fn type_letter(&self, letter: u32) {
        if let Some(text) = &mut *self.typed.borrow_mut() {
            match char::from_u32(letter) {
                Some('\u{8}') => drop(text.pop()),
                Some(c @ '0'..='9') if text.len() < 9 => text.push(c),
                Some('x' | 'X' | '*' | ' ') if !text.is_empty() && !text.contains('x') => text.push('x'),
                _ => return,
            }
        }
        self.redraw();
    }

    fn key(&self, vk: VIRTUAL_KEY) {
        if self.typed.borrow().is_some() {
            match vk {
                VK_ESCAPE => {
                    self.typed.replace(None);
                    self.error.borrow_mut().clear();
                }
                VK_RETURN | VK_TAB => drop(self.finish_typing()),
                // The rest arrives as letters.
                _ => return,
            }
            return self.redraw();
        }
        if let Some(item) = self.listening.get() {
            return self.new_hotkey(item, vk);
        }
        let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
        match (vk, self.focus.get()) {
            (VK_ESCAPE, _) if self.trim.borrow().is_some() => self.stop_trimming(),
            (VK_ESCAPE, _) if self.chosen.borrow().is_some() => self.stop_choosing(),
            (VK_ESCAPE, _) => return self.close(),
            // shortcut: goes to the next keyframe only when that is within a second, like in Aurora Vision's own clips.
            (VK_LEFT, Some(TrimStart)) => self.move_end(TrimStart, |v| v.start - SECOND / 2),
            (VK_RIGHT, Some(TrimStart)) => self.move_end(TrimStart, |v| v.start + SECOND * 5 / 4),
            (VK_LEFT, Some(TrimStop)) => self.move_end(TrimStop, |v| v.stop - SECOND / 10),
            (VK_RIGHT, Some(TrimStop)) => self.move_end(TrimStop, |v| v.stop + SECOND / 10),
            (VK_SPACE, None | Some(TrimPlay | TrimStart | TrimStop)) if self.trim.borrow().is_some() => return self.press(TrimPlay),
            (VK_RETURN, Some(TrimPlay)) => return self.press(TrimPlay),
            (VK_TAB, focus) => {
                let items: Vec<_> = self.items().into_iter().map(|(i, _)| i).collect();
                let count = items.len();
                let at = focus.and_then(|f| items.iter().position(|i| *i == f));
                let at = match (at, down(VK_SHIFT)) {
                    (None, false) => 0,
                    (None, true) => count - 1,
                    (Some(n), false) => (n + 1) % count,
                    (Some(n), true) => (n + count - 1) % count,
                };
                self.focus.set(Some(items[at]));
                self.keyboard.set(true);
                if let item @ (Play(_) | Trim(_) | ForDiscord(_) | Delete(_) | DeleteCopy(_)) = items[at] {
                    // Scrolls to it.
                    let layout = self.layout();
                    let [_, t, _, b] = layout.area(item);
                    let by = (b + GAP - layout.bottom()).max(0).min(t - CLIPS_TOP) + (t - CLIPS_TOP).min(0);
                    self.scroll_to(layout.scroll + by);
                }
            }
            (VK_LEFT | VK_RIGHT, Some(item @ (Length | Quality | Monitor | Resolution | Rate | Bitrate | MicVolume | PcVolume | DiscordVolume | OwnVolume | MicDevice | PcDevice | Storage | DiscordFormat | PcSound | MicFile))) => {
                self.draft.borrow_mut().step(item, vk == VK_RIGHT)
            }
            (VK_SPACE | VK_RETURN, Some(item @ (Page(_) | Quality | Resolution | Storage | DiscordFormat | PcSound | Rate | Monitor | MicDevice | PcDevice | Stretch | Hevc | Mouse | Mic | MicFile | DesktopFolder | Startup | Auto | Status | Boost | SaveKey | RecordKey | OnOffKey | DiscordKey | MicKey | ShotKey | Browse | Recorders | Update | Report | Log | Discord | Donate | Play(_) | Trim(_) | TrimSave | TrimBack | ForDiscord(_) | Delete(_) | DeleteCopy(_) | Select | SelectAll | SelectStop | DeleteSelected | Folder | Games | Cancel | Minimize | Maximize | Close | Save))) => {
                return self.press(item);
            }
            (VK_RETURN, _) if self.trim.borrow().is_none() => return self.save(),
            _ => {}
        }
        self.redraw();
    }

    fn new_hotkey(&self, item: Item, vk: VIRTUAL_KEY) {
        // Wait for the main key while Ctrl, Alt, Shift or the Windows key is held.
        if matches!(vk, VK_CONTROL | VK_MENU | VK_SHIFT | VK_LWIN | VK_RWIN) {
            return;
        }
        let bit = |k: VIRTUAL_KEY, bit: u32| if unsafe { GetKeyState(k.0 as i32) } < 0 { bit } else { 0 };
        if vk != VK_ESCAPE {
            match config::hotkey_from(bit(VK_MENU, 1) | bit(VK_CONTROL, 2) | bit(VK_SHIFT, 4), vk.0 as u32) {
                Ok(key) => {
                    let warning = if key.takes_a_key() { format!("Aurora Vision takes {} for itself now. It won't work in games or for typing.", key.text) } else { String::new() };
                    let mut draft = self.draft.borrow_mut();
                    *match item {
                        SaveKey => &mut draft.config.save_key,
                        RecordKey => &mut draft.config.record_key,
                        DiscordKey => &mut draft.config.discord_key,
                        MicKey => &mut draft.config.mic_key,
                        ShotKey => &mut draft.config.shot_key,
                        _ => &mut draft.config.on_off_key,
                    } = key;
                    *self.error.borrow_mut() = warning;
                }
                // Keep listening, so another key can be tried right away.
                Err(e) => {
                    *self.error.borrow_mut() = e;
                    return self.redraw();
                }
            }
        }
        self.listening.set(None);
        self.redraw();
    }

    fn check(&self, c: &Config) -> std::result::Result<(), String> {
        // An error is shown on the page where it can be fixed.
        let page = self.page.replace(HOTKEYS);
        let keys = [&c.save_key, &c.record_key, &c.on_off_key, &c.discord_key, &c.shot_key, &c.mic_key];
        if (1..keys.len()).any(|i| keys[..i].contains(&keys[i])) {
            return Err("The hotkeys must be different from each other.".into());
        }
        // The last one is not taken without a microphone.
        for Hotkey { text, modifiers, vk } in keys.into_iter().take(if c.mic { 7 } else { 6 }) {
            // The app's own hotkeys are off while this window is open, so a failure means another app.
            unsafe {
                RegisterHotKey(Some(self.window), 1, HOT_KEY_MODIFIERS(*modifiers), *vk)
                    .map_err(|_| format!("{text} is already used by another app. Pick another."))?;
                let _ = UnregisterHotKey(Some(self.window), 1);
            }
        }
        self.page.set(APP);
        std::fs::create_dir_all(&c.output).map_err(|e| format!("Cannot use that folder: {e}"))?;
        self.page.set(page);
        Ok(())
    }

    fn save(&self) {
        let mut config = self.draft.borrow().config.clone();
        // Nothing changed, so there is no reason to clear the replay.
        if !self.changed() {
            return;
        }
        if let Some(size) = self.new_size(&config) {
            config.window_size = size;
        }
        // The hotkey may have changed it meanwhile. One that was just turned on should be heard.
        config.mic_muted = self.original.borrow().mic && MUTED.load(Ordering::Relaxed);
        match self.check(&config).and_then(|()| config::save(&self.file, &config)) {
            // The window stays open, so more can be changed.
            Ok(()) => {
                self.error.borrow_mut().clear();
                self.draft.borrow_mut().config = config.clone();
                self.original.replace(config);
                // The button is gone now.
                self.focus.set(None);
                self.hover.set(None);
                if self.gallery() {
                    self.look_for_clips();
                }
                (self.on_done)(true);
            }
            Err(e) => *self.error.borrow_mut() = e,
        }
        self.redraw();
    }

    /// The size to remember, if it changed. Filling the screen is not remembered, also when it is minimized from there.
    fn new_size(&self, c: &Config) -> Option<(u32, u32)> {
        let at = self.layout();
        let size = (at.width as u32, at.height as u32);
        (size != c.window_size && !unsafe { IsZoomed(self.window).as_bool() || IsIconic(self.window).as_bool() }).then_some(size)
    }

    /// Draws everything in the scale of another monitor, where Windows wants the window in `to`.
    fn rescale(&self, dpi: i32, to: RECT) {
        unsafe {
            let mut screen = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromRect(&to, MONITOR_DEFAULTTONEAREST), &mut screen);
            let desk = screen.rcWork;
            self.dpi.set(fitting(dpi, &desk));
            for f in self.fonts.replace(make_fonts(self.dpi.get())) {
                let _ = DeleteObject(f.into());
            }
            // Made again in the new size.
            self.pictures.lock().unwrap().clear();
            let (width, height) = ((to.right - to.left).min(desk.right - desk.left), (to.bottom - to.top).min(desk.bottom - desk.top));
            let _ = SetWindowPos(self.window, None, to.left, to.top, width, height, SWP_NOZORDER | SWP_NOACTIVATE);
        }
        self.scroll_to(self.scroll.get());
        self.redraw();
    }

    fn close(&self) {
        // Only the size, so everything else in the file stays as it was.
        if let Ok(mut c) = config::load(&self.file, false) {
            if let Some(size) = self.new_size(&c) {
                c.window_size = size;
                let _ = config::save(&self.file, &c);
            }
        }
        FORM.set(None);
        unsafe {
            let _ = DestroyWindow(self.window);
            for f in self.fonts.get() {
                let _ = DeleteObject(f.into());
            }
            GdiplusShutdown(self.gdi_plus);
        }
        (self.on_done)(false);
    }
}
