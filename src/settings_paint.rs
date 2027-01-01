//! Drawing of the settings window.

use super::*;

impl Painter<'_> {
    fn px(&self, n: i32) -> i32 {
        n * self.form.dpi.get() / 96
    }

    fn scale(&self) -> f32 {
        self.form.dpi.get() as f32 / 96.0
    }

    fn fill(&self, [l, t, r, b]: [i32; 4], rgb: u32) {
        let rect = RECT { left: self.px(l), top: self.px(t), right: self.px(r), bottom: self.px(b) };
        unsafe {
            let brush = CreateSolidBrush(color(rgb));
            FillRect(self.dc, &rect, brush);
            let _ = DeleteObject(brush.into());
        }
    }

    /// The outline of a box with round corners.
    fn round_path(&self, [l, t, r, b]: [i32; 4], radius: i32) -> *mut GpPath {
        let [l, t, r, b] = [l, t, r, b].map(|n| self.px(n) as f32);
        let d = (self.px(radius) * 2) as f32;
        let mut path = std::ptr::null_mut();
        unsafe {
            GdipCreatePath(FillModeAlternate, &mut path);
            for (x, y, start) in [(l, t, 180.0), (r - d, t, 270.0), (r - d, b - d, 0.0), (l, b - d, 90.0)] {
                GdipAddPathArc(path, x, y, d, d, start, 90.0);
            }
            GdipClosePathFigure(path);
        }
        path
    }

    /// A box with round corners, filled or as an outline.
    fn round(&self, area: [i32; 4], radius: i32, rgb: u32, filled: bool) {
        let path = self.round_path(area, radius);
        unsafe {
            if filled {
                let mut brush = std::ptr::null_mut();
                GdipCreateSolidFill(0xFF000000 | rgb, &mut brush);
                GdipFillPath(self.graphics, brush as _, path);
                GdipDeleteBrush(brush as _);
            } else {
                let mut pen = std::ptr::null_mut();
                GdipCreatePen1(0xFF000000 | rgb, 1.0 * self.form.dpi.get() as f32 / 96.0, UnitPixel, &mut pen);
                GdipDrawPath(self.graphics, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
        }
    }

    /// A box with round corners, filled from one color at its left to another at its right.
    fn soft(&self, area @ [l, _, r, _]: [i32; 4], radius: i32, (left, right): (u32, u32)) {
        // A bit wider than the box, or its first column gets the last color.
        let [from, to] = [self.px(l) - 1, self.px(r) + 1].map(|x| PointF { X: x as f32, Y: 0.0 });
        let path = self.round_path(area, radius);
        unsafe {
            let mut brush = std::ptr::null_mut();
            GdipCreateLineBrush(&from, &to, 0xFF000000 | left, 0xFF000000 | right, WrapModeTileFlipXY, &mut brush);
            GdipFillPath(self.graphics, brush as _, path);
            GdipDeleteBrush(brush as _);
            GdipDeletePath(path);
        }
    }

    fn text(&self, text: &str, [l, t, r, b]: [i32; 4], font: usize, rgb: u32, format: DRAW_TEXT_FORMAT) {
        let mut rect = RECT { left: self.px(l), top: self.px(t), right: self.px(r), bottom: self.px(b) };
        if rect.right <= rect.left || rect.bottom <= rect.top {
            return;
        }
        let mut text: Vec<u16> = text.encode_utf16().collect();
        // Only a part of the window may be drawn again.
        if text.is_empty() || !unsafe { RectVisible(self.dc, &rect) }.as_bool() {
            return;
        }
        unsafe {
            if self.form.glass && font != ICON {
                return crate::glass::text(self.dc, self.form.fonts.get()[font], &mut text, rect, (rgb, rgb), format | DT_NOPREFIX);
            }
            SelectObject(self.dc, self.form.fonts.get()[font].into());
            SetTextColor(self.dc, color(rgb));
            DrawTextW(self.dc, &mut text, &mut rect, format | DT_NOPREFIX);
        }
    }

    /// Smooth filled circle.
    fn circle(&self, x: i32, y: i32, radius: i32, rgb: u32) {
        let (x, y, r) = (self.px(x) as f32, self.px(y) as f32, self.px(radius) as f32);
        unsafe {
            let mut brush = std::ptr::null_mut();
            GdipCreateSolidFill(0xFF000000 | rgb, &mut brush);
            GdipFillEllipse(self.graphics, brush as _, x - r, y - r, r * 2.0, r * 2.0);
            GdipDeleteBrush(brush as _);
        }
    }

    /// Smooth connected lines.
    fn lines(&self, points: &[(i32, i32)], rgb: u32) {
        unsafe {
            let mut pen = std::ptr::null_mut();
            GdipCreatePen1(0xFF000000 | rgb, 1.6 * self.form.dpi.get() as f32 / 96.0, UnitPixel, &mut pen);
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapFlat);
            GdipSetPenLineJoin(pen, LineJoinRound);
            for p in points.windows(2) {
                let [a, b] = [p[0], p[1]].map(|(x, y)| (self.px(x) as f32, self.px(y) as f32));
                GdipDrawLine(self.graphics, pen, a.0, a.1, b.0, b.1);
            }
            GdipDeletePen(pen);
        }
    }

    /// The logo and the name in the top bar.
    fn title(&self) {
        const LOGO: i32 = 38;
        const START: i32 = 24;
        let left = START + LOGO + 10;
        if let Ok(icon) = crate::load_icon(5, self.px(LOGO)) {
            let (x, y, size) = (self.px(START), self.px((HEADER_HEIGHT - LOGO) / 2), self.px(LOGO));
            let _ = unsafe { DrawIconEx(self.dc, x, y, icon, size, size, 0, None, DI_NORMAL) };
            let _ = unsafe { DestroyIcon(icon) };
        }
        self.text("Aurora Vision", [left, 14, left + 180, 62], TITLE, WHITE, DT_VCENTER | DT_SINGLELINE | DT_LEFT);
    }

    fn hover(&self, item: Item) -> bool {
        self.form.hover.get() == Some(item)
    }

    fn name(&self, item: Item, name: &str, rgb: u32) {
        self.text(name, self.at.name_area(item), PLAIN, rgb, DT_VCENTER | DT_SINGLELINE | DT_LEFT);
    }

    /// A name and value with a slider under them, and maybe a small note with its color in between.
    fn slider(&self, item: Item, name: &str, draft: &Draft, note: Option<(&str, u32)>) {
        let [l, t, r, b] = self.at.area(item);
        let usable = match item {
            MicVolume => draft.config.mic,
            PcVolume => draft.config.pc_sound,
            DiscordVolume => draft.config.discord_heard(),
            _ => true,
        };
        let rgb = if usable { TEXT } else { HINT };
        let name_area @ [_, top, ..] = self.at.name_area(item);
        self.text(name, name_area, PLAIN, rgb, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
        self.text(&draft.label(item), [r - 100, top, r, top + 20], PLAIN, rgb, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        if let Some((note, rgb)) = note {
            self.text(note, [l, top + 19, r, top + 36], SMALL, rgb, DT_SINGLELINE | DT_LEFT | DT_END_ELLIPSIS);
        }
        let y = (t + b) / 2;
        let (left, right) = self.at.track(item);
        let knob = left + (draft.part(item) * (right - left) as f32) as i32;
        self.round([l, y - 3, r, y + 4], 3, TRACK, true);
        if usable {
            self.round([l, y - 3, knob.max(l + 4), y + 4], 3, SOFT.0, true);
        }
        if usable && self.hover(item) {
            self.circle(knob, y, 10, 0x4A4A52);
        }
        self.circle(knob, y, if usable { 8 } else { 7 }, if usable { WHITE } else { HINT });
    }

    fn group_title(&self, title: &str, top: i32) {
        self.text(title, [LEFT + 4, top - 24, self.at.right(), top - 4], SMALL, DIM, DT_VCENTER | DT_SINGLELINE | DT_LEFT);
    }

    /// Opens a list of choices.
    fn dropdown(&self, item: Item, name: &str, usable: bool, draft: &Draft) {
        self.name(item, name, if usable { TEXT } else { HINT });
        self.dropdown_value(item, &draft.label(item), usable);
    }

    fn dropdown_value(&self, item: Item, value: &str, usable: bool) {
        let [l, t, r, b] = self.at.area(item);
        let pill = [l, t, r, b];
        if let (Resolution, Some(typed)) = (item, &*self.form.typed.borrow()) {
            self.round(pill, 10, if self.hover(item) { SELECTED } else { 0x1F1F24 }, true);
            self.round(pill, 10, ACCENT, false);
            let (text, rgb) = if typed.is_empty() { ("like 1440x1080".into(), HINT) } else { (format!("{typed}|"), WHITE) };
            return self.text(&text, [l + 12, t, r - 14, b], PLAIN, rgb, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        }
        let hover = usable && self.hover(item);
        if hover {
            self.round(pill, 10, SELECTED, true);
        } else if usable {
            self.round(pill, 10, 0x1F1F24, true);
        }
        self.round(pill, 10, if hover { 0x4A4A52 } else if usable { LINE } else { SEP }, false);
        let rgb = if !usable { HINT } else if hover { WHITE } else { TEXT };
        self.text(value, [l + 12, t, r - 28, b], PLAIN, rgb, DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
        let y = (t + b) / 2;
        self.lines(&[(r - 17, y - 1), (r - 13, y + 3), (r - 9, y - 1)], if !usable { TRACK } else if hover { WHITE } else { DIM });
    }

    fn switch(&self, item: Item, name: &str, usable: bool, on: bool) {
        let [l, t, r, b] = self.at.area(item);
        self.name(item, name, if usable { TEXT } else { HINT });
        let y = (t + b) / 2;
        // The switch that was clicked last slides over for a moment.
        let part = match self.form.toggled.get() {
            Some((last, target)) if last == item && self.form.hover_mix.get() < 1.0 => {
                let eased = ease(self.form.hover_mix.get());
                if target { eased } else { 1.0 - eased }
            }
            _ => if on { 1.0 } else { 0.0 },
        };
        let lit = blend(TRACK, 0xE9E9EC, part);
        if usable && self.hover(item) {
            self.round([l - 4, y - 16, r + 4, y + 16], 16, SELECTED, true);
        }
        self.round([l, y - 13, r, y + 13], 13, lit, true);
        let knob = (l + 14) as f32 + part * (r - l - 28) as f32;
        let rgb = if !usable { BACK } else if part > 0.5 { ON_PRIMARY } else { DIM };
        self.circle(knob.round() as i32, y, 9, rgb);
    }

    /// A folder, or a button with a hotkey or what it does.
    fn link(&self, item: Item, name: &str, value: &str) {
        let [l, t, r, b] = self.at.area(item);
        self.name(item, name, TEXT);
        if item == Browse {
            let hover = self.hover(item);
            if hover {
                self.round([l, t, r, b], 10, SELECTED, true);
            }
            self.text(value, [l + 10, t, r - 8, b], PLAIN, if hover { WHITE } else { TEXT }, DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_PATH_ELLIPSIS);
            return;
        }
        let listening = self.form.listening.get() == Some(item);
        let hover = self.hover(item);
        let (value, rgb) = if listening { ("Press the new keys".to_string(), DIM) } else { (value.to_string(), if hover { WHITE } else { TEXT }) };
        let pill = [l, t, r, b];
        if hover {
            self.round(pill, 10, SELECTED, true);
        } else {
            self.round(pill, 10, 0x1F1F24, true);
        }
        self.round(pill, 10, if listening { WHITE } else if hover { 0x4A4A52 } else { LINE }, false);
        self.text(&value, pill, PLAIN, rgb, CENTER);
    }

    /// The button that quits other recorders.
    fn recorders(&self) {
        const NAME: &str = "Maximum performance";
        let button = match self.form.closing.get() {
            Closing::No => "Optimize",
            Closing::ObsStays => "Quit OBS anyway",
            _ => "Closing...",
        };
        if *self.form.others.borrow() != Others::Nobody {
            return self.link(Recorders, NAME, button);
        }
        self.name(Recorders, NAME, TEXT);
        let area @ [l, t, r, b] = self.at.area(Recorders);
        self.round([l, t, r, b], 10, 0x1B1B1F, true);
        self.round([l, t, r, b], 10, SEP, false);
        self.text("Optimized", area, PLAIN, HINT, CENTER);
    }

    /// This version, and what can be done to get a newer one.
    fn update(&self) {
        self.name(Update, &format!("Version {}", update::VERSION), TEXT);
        let (news, problem) = self.form.news.lock().unwrap().clone();
        let (text, usable) = match &news {
            News::Unknown => ("Check for updates".into(), true),
            News::Looking => ("Checking...".into(), false),
            News::Newest => ("This is the newest".into(), false),
            News::Ready(r) => (format!("Update to {}", r.version), true),
            News::Fetching => ("Updating...".into(), false),
        };
        let area @ [l, t, r, b] = self.at.area(Update);
        let hover = usable && self.hover(Update);
        if matches!(news, News::Ready(_)) {
            self.soft([l, t, r, b], 10, if hover { BRIGHT } else { SOFT });
            self.text(&text, area, PLAIN, ON_PRIMARY, CENTER);
        } else {
            if hover {
                self.round([l, t, r, b], 10, SELECTED, true);
            } else {
                self.round([l, t, r, b], 10, 0x1F1F24, true);
            }
            self.round([l, t, r, b], 10, if hover { 0x4A4A52 } else if usable { LINE } else { SEP }, false);
            self.text(&text, area, PLAIN, if usable { TEXT } else { HINT }, CENTER);
        }
        if !problem.is_empty() {
            let end = if self.at.footer { self.at.area(Cancel)[0] - 16 } else { self.at.right() - INSET };
            self.text(&problem, [LEFT + INSET, 716, end, 748], SMALL, ERROR, DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS);
        }
    }

    /// The picture of a clip, or an empty box until there is one.
    fn picture(&self, clip: &Path, area: [i32; 4]) {
        self.round(area, 12, PANEL, true);
        let pictures = self.form.pictures.lock().unwrap();
        if let Some((_, Some(picture))) = pictures.iter().find(|p| p.0 == clip) {
            // What does not fit is cut off at both sides, because not every video is 16:9.
            self.image(picture, area);
        }
    }

    /// A whole picture in a box with round corners. In a big window this takes 5 ms and `image` 58, too slow while dragging.
    fn still(&self, picture: &Picture, area: [i32; 4]) {
        let [l, t, r, b] = area.map(|n| self.px(n));
        unsafe {
            let mut size = BITMAP::default();
            GetObjectW(picture.0.into(), size_of::<BITMAP>() as i32, Some(&mut size as *mut _ as _));
            let scale = ((r - l) as f32 / size.bmWidth as f32).min((b - t) as f32 / size.bmHeight as f32);
            let [width, height] = [size.bmWidth, size.bmHeight].map(|n| (n as f32 * scale).round() as i32);
            let round = CreateRoundRectRgn(l, t, r + 1, b + 1, self.px(24), self.px(24));
            let from = CreateCompatibleDC(Some(self.dc));
            let old = SelectObject(from, picture.0.into());
            let before = SaveDC(self.dc);
            ExtSelectClipRgn(self.dc, Some(round), RGN_AND);
            SetStretchBltMode(self.dc, HALFTONE);
            let _ = StretchBlt(self.dc, (l + r - width) / 2, (t + b - height) / 2, width, height, Some(from), 0, 0, size.bmWidth, size.bmHeight, SRCCOPY);
            let _ = RestoreDC(self.dc, before);
            SelectObject(from, old);
            let _ = DeleteDC(from);
            let _ = DeleteObject(round.into());
        }
    }

    /// A picture that fills a box with round corners.
    fn image(&self, picture: &Picture, area: [i32; 4]) {
        unsafe {
            let mut size = BITMAP::default();
            GetObjectW(picture.0.into(), size_of::<BITMAP>() as i32, Some(&mut size as *mut _ as _));
            let [l, t, r, b] = area.map(|n| self.px(n) as f32);
            let (width, height) = (size.bmWidth as f32, size.bmHeight as f32);
            let scale = ((r - l) / width).max((b - t) / height);
            let (x, y) = (l + (r - l - width * scale) / 2.0, t + (b - t - height * scale) / 2.0);
            // Made smaller by GDI first, because GDI+ takes much longer for it.
            let (x, y) = (x.floor(), y.floor());
            let (wide, high) = ((width * scale).ceil() as i32 + 1, (height * scale).ceil() as i32 + 1);
            let (from, to) = (CreateCompatibleDC(Some(self.dc)), CreateCompatibleDC(Some(self.dc)));
            let small = CreateCompatibleBitmap(self.dc, wide, high);
            let old = (SelectObject(from, picture.0.into()), SelectObject(to, small.into()));
            SetStretchBltMode(to, HALFTONE);
            let _ = StretchBlt(to, 0, 0, wide, high, Some(from), 0, 0, size.bmWidth, size.bmHeight, SRCCOPY);
            SelectObject(from, old.0);
            SelectObject(to, old.1);
            let _ = DeleteDC(from);
            let _ = DeleteDC(to);
            let (mut image, mut brush) = (std::ptr::null_mut(), std::ptr::null_mut());
            GdipCreateBitmapFromHBITMAP(small, HPALETTE::default(), &mut image);
            GdipCreateTexture(image as _, WrapModeClamp, &mut brush);
            GdipTranslateTextureTransform(brush, x, y, MatrixOrderPrepend);
            let path = self.round_path(area, 12);
            GdipSetInterpolationMode(self.graphics, InterpolationModeNearestNeighbor);
            GdipFillPath(self.graphics, brush as _, path);
            GdipSetInterpolationMode(self.graphics, InterpolationModeHighQualityBicubic);
            let _ = DeleteObject(small.into());
            GdipDeletePath(path);
            GdipDeleteBrush(brush as _);
            GdipDisposeImage(image as _);
        }
    }

    /// The clip that is being cut shorter: the picture at the end that was moved last, and both ends on a line.
    fn trimming(&self, trimmer: &Trimmer) {
        let area @ [l, t, r, b] = self.at.trim_box();
        let view = trimmer.view.lock().unwrap();
        self.round(area, 12, PANEL, true);
        self.round(area, 12, LINE, false);
        if let Some(picture) = &view.picture {
            self.still(picture, area);
            if !view.playing && view.video.is_none() && !view.held && !view.unplayable {
                self.play_sign((l + r) / 2, (t + b) / 2, self.hover(TrimPlay));
            }
        } else {
            let text = match () {
                _ if view.failed => "This clip can't be opened. It may still be recording.",
                _ if view.blind && !crate::encoder::opens_hevc() => "Windows can't show HEVC videos on this PC, but you can trim it.",
                _ if view.blind => "Windows can't show this video, but you can trim it.",
                _ => "Opening the clip",
            };
            self.text(text, [l + INSET, t, r - INSET, b], PLAIN, DIM, CENTER);
        }
        let usable = view.length > trim::SHORTEST;
        let (from, to) = (self.at.cut_at(self.at.cut.0), self.at.cut_at(self.at.cut.1));
        if usable {
            let line = DT_VCENTER | DT_SINGLELINE;
            self.text(&moment(view.start), [l, b + 12, r, b + 32], PLAIN, TEXT, line | DT_LEFT);
            self.text(&moment(view.stop), [l, b + 12, r, b + 32], PLAIN, TEXT, line | DT_RIGHT);
            let length = view.stop - view.start;
            let size = file_size((trimmer.bytes as f64 * length as f64 / view.length as f64) as u64);
            self.text(&format!("{} long, about {size}", moment(length)), [l, b + 12, r, b + 32], SMALL, HINT, line | DT_CENTER);
        }
        let y = b + 54;
        self.fill([l + 8, y - 2, r - 8, y + 3], TRACK);
        if usable {
            self.round([from, y - 3, to, y + 4], 3, 0xE9E9EC, true);
            for (item, x) in [(TrimStart, from - 7), (TrimStop, to)] {
                let held = self.hover(item) || self.form.dragging.get() == Some(item);
                let grow = held as i32;
                self.round([x - grow, y - 12 - grow, x + 7 + grow, y + 13 + grow], 5, if held { WHITE } else { 0xD8D8DC }, true);
            }
            if let Some(at) = view.at {
                let x = self.at.cut_at(at as f32 / view.length as f32);
                self.fill([x - 1, y - 8, x + 1, y + 9], WHITE);
            }
            if view.unplayable {
                self.text("Windows can't play this clip.", [l, b + 82, self.at.area(TrimBack)[0] - 4, b + 116], SMALL, HINT, DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
            }
        }
        let back = self.at.area(TrimBack);
        let back_hover = self.hover(TrimBack);
        if back_hover {
            self.round(back, 10, SELECTED, true);
        } else {
            self.round(back, 10, 0x1F1F24, true);
        }
        self.round(back, 10, if back_hover { 0x4A4A52 } else { LINE }, false);
        self.text("Back", back, PLAIN, if back_hover { WHITE } else { TEXT }, CENTER);
        let save = self.at.area(TrimSave);
        if view.start > 0 || view.stop < view.length {
            self.soft(save, 10, if self.hover(TrimSave) { BRIGHT } else { SOFT });
            self.text("Save clip", save, PLAIN, ON_PRIMARY, CENTER);
        } else {
            self.round(save, 10, 0x1B1B1F, true);
            self.round(save, 10, SEP, false);
            self.text("Save clip", save, PLAIN, HINT, CENTER);
        }
    }

    /// A triangle on a dark disc, over the picture.
    fn play_sign(&self, x: i32, y: i32, hover: bool) {
        let scale = self.form.dpi.get() as f32 / 96.0;
        let (x, y) = (self.px(x) as f32, self.px(y) as f32);
        unsafe {
            let (mut disc, mut white) = (std::ptr::null_mut(), std::ptr::null_mut());
            GdipCreateSolidFill(if hover { 0xC0111113 } else { 0x99111113 }, &mut disc);
            GdipCreateSolidFill(0xFF000000 | WHITE, &mut white);
            GdipFillEllipse(self.graphics, disc as _, x - 24.0 * scale, y - 24.0 * scale, 48.0 * scale, 48.0 * scale);
            // A bit to the right, or it looks off.
            let points = [(-6.0, -10.0), (11.0, 0.0), (-6.0, 10.0)].map(|(h, v)| PointF { X: x + h * scale, Y: y + v * scale });
            GdipFillPolygon(self.graphics, white as _, points.as_ptr(), 3, FillModeAlternate);
            GdipDeleteBrush(disc as _);
            GdipDeleteBrush(white as _);
        }
    }

    /// The clips or the screenshots.
    fn clips(&self, _draft: &Draft) {
        let shots = self.at.shots;
        let clips = self.form.clips.borrow();
        let chosen = self.form.chosen.borrow();
        let today = unsafe { GetLocalTime() };
        let today = (today.wYear as i32, today.wMonth as i32, today.wDay as i32);
        for (n, path) in clips.iter().enumerate() {
            let [l, t, r, b] = self.at.card(n);
            if b < HEADER_HEIGHT || t > self.at.bottom() {
                continue;
            }
            let below = b - CAPTION;
            self.picture(path, [l, t, r, below]);
            if let Some(bytes) = self.form.clip_sizes.borrow().get(n) {
                let text = file_size(*bytes);
                let area = [r - 18 - 7 * text.len() as i32, t + 8, r - 8, t + 28];
                self.round(area, 6, BACK, true);
                self.text(&text, area, SMALL, TEXT, CENTER);
            }
            if let Some(chosen) = &*chosen {
                let (x, y, on) = (l + 18, t + 18, chosen.contains(path));
                self.circle(x, y, 11, if on || self.hover(Play(n)) { WHITE } else { DIM });
                self.circle(x, y, 10, BACK);
                if on {
                    self.round([l, t, r, below], 12, WHITE, false);
                    self.lines(&[(x - 4, y), (x - 1, y + 3), (x + 4, y - 3)], WHITE);
                }
            } else if !shots && self.hover(Play(n)) && self.form.deleting.get() != Some(n) {
                let (x, y) = ((l + r) / 2, (t + below) / 2);
                self.circle(x, y, 21, 0xCC111113);
                self.round([x - 21, y - 21, x + 21, y + 21], 21, 0x66FFFFFF, false);
                let pts = [(x - 5, y - 8), (x + 9, y), (x - 5, y + 8), (x - 5, y - 8)];
                self.lines(&pts, WHITE);
            }
            let file = path.file_stem().unwrap_or_default().to_string_lossy();
            let (name, time) = name_and_time(&file, today).unwrap_or((&file, String::new()));
            // The small line also tells what the icon under the mouse does.
            let asking = self.form.deleting.get() == Some(n);
            let (copy, delete, cut) = (self.hover(ForDiscord(n)), self.hover(Delete(n)), self.hover(Trim(n)));
            let (has_copy, delete_copy) = (self.form.copies.borrow().get(n) == Some(&true), self.hover(DeleteCopy(n)));
            let (small, rgb) = match () {
                _ if asking => ("Delete forever?", ERROR),
                _ if cut => ("Trim", ACCENT),
                _ if delete => ("Delete", ERROR),
                _ if delete_copy => ("Delete copy", ERROR),
                _ if copy && has_copy => ("For Discord", ACCENT),
                _ if copy && shots => ("Copy", ACCENT),
                _ if copy => ("Copy for Discord", ACCENT),
                _ => (time.as_str(), HINT),
            };
            let line = DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS;
            let end = if chosen.is_some() { r } else if shots { r - 42 } else if has_copy { r - 128 } else { r - 98 };
            self.text(name, [l + 2, below + 4, end, below + 26], PLAIN, TEXT, line | DT_LEFT);
            self.text(small, [l + 2, below + 25, end, below + 44], SMALL, rgb, line | DT_LEFT);
            if chosen.is_some() {
                continue;
            }
            let icons: Vec<Item> = if shots {
                vec![ForDiscord(n), Delete(n)]
            } else if has_copy {
                vec![DeleteCopy(n), Trim(n), ForDiscord(n), Delete(n)]
            } else {
                vec![Trim(n), ForDiscord(n), Delete(n)]
            };
            for item in icons {
                let a = self.at.area(item);
                if self.hover(item) {
                    self.round(a, 8, ROW_HOVER, true);
                }
            }
            if has_copy {
                // The copy icon with a small cross on its corner.
                let area = self.at.area(DeleteCopy(n));
                let rgb = if delete_copy { ERROR } else { DIM };
                self.clip_icon(DeleteCopy(n), rgb);
                let (x, y) = (area[2] - 7, area[3] - 8);
                self.circle(x, y, 6, PANEL);
                self.lines(&[(x - 3, y - 3), (x + 3, y + 3)], rgb);
                self.lines(&[(x + 3, y - 3), (x - 3, y + 3)], rgb);
            }
            if !shots {
                self.clip_icon(Trim(n), if cut { ACCENT } else { DIM });
            }
            self.clip_icon(ForDiscord(n), if copy { ACCENT } else { DIM });
            self.clip_icon(Delete(n), if asking || delete { ERROR } else { DIM });
        }
        match clips.len() {
            0 => {}
            1 => self.group_title(if shots { "1 screenshot" } else { "1 clip" }, CLIPS_TOP - self.at.scroll),
            n => self.group_title(&format!("{n} {}", if shots { "screenshots" } else { "clips" }), CLIPS_TOP - self.at.scroll),
        }
        if chosen.is_none() && !clips.is_empty() {
            self.text("Select", self.at.area(Select), SMALL, if self.hover(Select) { WHITE } else { DIM }, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
        }
        let max = self.at.max_scroll(clips.len());
        if max > 0 {
            let (top, space) = (HEADER_HEIGHT + 12, self.at.bottom() - HEADER_HEIGHT - 24);
            let length = (space * space / (space + max)).max(28);
            let y = top + (space - length) * self.at.scroll / max;
            self.round([self.at.width - 12, y, self.at.width - 8, y + length], 2, TRACK, true);
        }
        if clips.is_empty() {
            let text = if shots { "No screenshots yet" } else { "No clips yet" };
            self.text(text, [LEFT, HEADER_HEIGHT + 80, self.at.right(), self.at.bottom() - 40], PLAIN, HINT, CENTER);
        }
        let [fl, ft, fr, fb] = self.at.area(Folder);
        let folder_hover = self.hover(Folder);
        if folder_hover {
            self.round([fl, ft, fr, fb], 10, SELECTED, true);
        } else {
            self.round([fl, ft, fr, fb], 10, 0x1F1F24, true);
        }
        self.round([fl, ft, fr, fb], 10, if folder_hover { 0x4A4A52 } else { LINE }, false);
        self.text("Open folder", [fl, ft, fr, fb], PLAIN, if folder_hover { WHITE } else { TEXT }, CENTER);
        if self.form.can_filter() && chosen.is_none() {
            let game = self.form.game.borrow();
            self.dropdown_value(Games, if game.is_empty() { "All games" } else { &game }, true);
        }
    }

    /// The icon of a button under a clip, 18 wide and high. It is drawn on a grid of 24.
    fn clip_icon(&self, item: Item, rgb: u32) {
        let [l, t, r, b] = self.at.area(item);
        let scale = 18.0 / 24.0 * self.form.dpi.get() as f32 / 96.0;
        let (left, top) = (self.px((l + r) / 2 - 9) as f32, self.px((t + b) / 2 - 9) as f32);
        unsafe {
            let mut pen = std::ptr::null_mut();
            GdipCreatePen1(0xFF000000 | rgb, 1.7 * scale, UnitPixel, &mut pen);
            GdipSetPenLineCap197819(pen, LineCapRound, LineCapRound, DashCapFlat);
            GdipSetPenLineJoin(pen, LineJoinRound);
            let lines = |points: &[(f32, f32)]| {
                let points: Vec<_> = points.iter().map(|(x, y)| PointF { X: left + x * scale, Y: top + y * scale }).collect();
                GdipDrawLines(self.graphics, pen, points.as_ptr(), points.len() as i32);
            };
            match item {
                // Scissors.
                Trim(_) => {
                    for y in [6.8, 17.2] {
                        GdipDrawEllipse(self.graphics, pen, left + 3.6 * scale, top + (y - 2.8) * scale, 5.6 * scale, 5.6 * scale);
                    }
                    lines(&[(8.7, 8.6), (20.0, 17.6)]);
                    lines(&[(8.7, 15.4), (20.0, 6.4)]);
                }
                Delete(_) => {
                    lines(&[(4.5, 7.0), (19.5, 7.0)]);
                    lines(&[(9.5, 7.0), (9.5, 4.0), (14.5, 4.0), (14.5, 7.0)]);
                    lines(&[(6.5, 7.0), (7.3, 20.0), (16.7, 20.0), (17.5, 7.0)]);
                }
                _ => {
                    let path = crate::popup::rounded(left + 9.0 * scale, top + 9.0 * scale, 11.0 * scale, 11.0 * scale, 2.8 * scale);
                    GdipDrawPath(self.graphics, pen, path);
                    GdipDeletePath(path);
                    lines(&[(5.6, 15.0), (4.6, 14.4), (4.0, 13.2), (4.0, 6.8), (4.8, 4.8), (6.8, 4.0), (13.2, 4.0), (14.4, 4.6), (15.0, 5.6)]);
                }
            }
            GdipDeletePen(pen);
        }
    }

    /// The top bar: page tabs in a glass capsule, the logo and name, and the window buttons.
    fn navbar(&self) {
        let page = self.form.page.get();
        let nav = self.at.nav_box();
        self.round(nav, 24, NAV, true);
        self.round(nav, 24, LINE, false);
        for (n, (name, _)) in PAGES.iter().enumerate() {
            let a @ [l, t, r, b] = self.at.area(Page(n));
            let open = page == n;
            let hover = self.hover(Page(n));
            if open {
                self.round(a, 23, 0xE9E9EC, true);
            } else if hover {
                self.round(a, 23, NAV_HOVER, true);
            }
            let rgb = if open { ON_PRIMARY } else if hover { WHITE } else { DIM };
            self.text(name, [l, t, r, b], PLAIN, rgb, CENTER);
        }
        self.title();
        for item in [Minimize, Maximize, Close] {
            let [l, t, r, b] = self.at.area(item);
            let hover = self.hover(item);
            if hover {
                self.round([l + 4, t + 4, r - 4, b - 4], 10, NAV_HOVER, true);
            }
            let (cx, cy) = ((l + r) / 2, (t + b) / 2);
            let rgb = if hover { WHITE } else { DIM };
            match item {
                Minimize => self.lines(&[(cx - 5, cy), (cx + 5, cy)], rgb),
                Maximize if unsafe { IsZoomed(self.form.window) }.as_bool() => {
                    self.round([cx - 4, cy - 1, cx + 4, cy + 6], 2, rgb, false);
                    self.lines(&[(cx - 1, cy - 4), (cx + 6, cy - 4), (cx + 6, cy + 3)], rgb);
                }
                Maximize => self.round([cx - 5, cy - 5, cx + 5, cy + 5], 2, rgb, false),
                _ => {
                    self.lines(&[(cx - 5, cy - 5), (cx + 5, cy + 5)], rgb);
                    self.lines(&[(cx + 5, cy - 5), (cx - 5, cy + 5)], rgb);
                }
            }
        }
        self.fill([0, HEADER_HEIGHT - 1, self.at.width + 1, HEADER_HEIGHT], LINE);
    }

    pub(super) fn paint(&self) {
        let draft = self.form.draft.borrow();
        let page = self.form.page.get();
        let (wide, high) = (self.px(self.at.width), self.px(self.at.height));
        let trimmer = self.form.trim.borrow();
        let gallery = trimmer.is_none() && self.form.gallery();

        // Dark glass base and the faint contour lines of the Aurora apps.
        self.fill([0, 0, self.at.width + 1, self.at.height + 1], BACK);
        unsafe { crate::glass::contours(self.graphics, wide as f32, high as f32, self.scale()); }

        // The page body below the top bar. Clipped so scrolled cards never draw into the bar.
        if trimmer.is_some() || gallery {
            unsafe { GdipSetClipRectI(self.graphics, 0, self.px(HEADER_HEIGHT), wide, high - self.px(HEADER_HEIGHT), CombineModeReplace); }
            match &*trimmer {
                Some(t) => self.trimming(t),
                None => self.clips(&draft),
            }
            unsafe { GdipSetClipRectI(self.graphics, 0, 0, wide, high, CombineModeReplace); }
        }

        // Groups of settings: glass cards with row lines.
        if trimmer.is_none() && !gallery {
            let right = self.at.right();
            for (name, rows) in PAGES[page].1 {
                let (top, bottom) = (rows[0], rows[rows.len() - 1]);
                self.group_title(name, top);
                self.round([LEFT, top, right, bottom], CARD_RADIUS, PANEL, true);
                self.round([LEFT, top, right, bottom], CARD_RADIUS, LINE, false);
                for y in &rows[1..rows.len() - 1] {
                    self.fill([LEFT + INSET, *y, right - INSET, y + 1], SEP);
                }
            }
        }

        // The top bar, page title and controls.
        self.navbar();
        self.text(if trimmer.is_some() { "Trim clip" } else { PAGES[page].0 }, [LEFT, 72, LEFT + 420, 108], HEADING, TEXT, DT_LEFT | DT_VCENTER | DT_SINGLELINE);

        let ram = draft.config.replay_seconds as u64 * draft.config.bitrate_mbps as u64 / 8;
        let ram = if draft.config.hevc { ram * 2 / 3 } else { ram };
        let (note, rgb) = if draft.config.drive {
            (" on the drive", HINT)
        } else if ram > crate::total_memory() / 8 {
            (", a lot for this PC. Lower the length or bit rate.", ERROR)
        } else {
            (" of RAM", HINT)
        };
        let ram = format!("Up to {ram} MB{note}");
        let right = self.at.right();
        match page {
            RECORDING => {
                self.slider(Length, "Replay length", &draft, Some((&ram, rgb)));
                self.dropdown(Storage, "Keep replay in", true, &draft);
                if self.form.hdr.get() {
                    self.text("HDR is on, so colors may look wrong", [LEFT + 240, 256, right - INSET, 276], SMALL, ERROR, DT_RIGHT | DT_VCENTER | DT_SINGLELINE);
                }
                self.slider(Bitrate, if draft.config.quality > 0 { "Highest bit rate" } else { "Bit rate" }, &draft, None);
                self.dropdown(Quality, "Quality", true, &draft);
                self.dropdown(Monitor, "What to record", true, &draft);
                self.dropdown(Resolution, "Resolution", true, &draft);
                self.dropdown(Rate, "Frame rate", true, &draft);
                let usable = draft.config.video_size.is_some();
                self.switch(Stretch, "Stretch to fill", usable, usable && draft.config.stretch);
                self.switch(Hevc, "Smaller video (HEVC)", true, draft.config.hevc);
                self.switch(Mouse, "Show the mouse", true, draft.config.mouse);
            }
            SOUND => {
                self.dropdown(PcSound, "Sound to record", true, &draft);
                self.dropdown(PcDevice, "Output", draft.config.pc_sound, &draft);
                self.slider(PcVolume, "Game volume", &draft, None);
                self.slider(DiscordVolume, "Discord volume", &draft, None);
                let muted = draft.config.mic && self.form.original.borrow().mic && MUTED.load(Ordering::Relaxed);
                self.dropdown(MicDevice, "Input", draft.config.mic, &draft);
                self.slider(MicVolume, "Microphone volume", &draft, None);
                self.switch(Mic, if muted { "Record microphone (off by hotkey)" } else { "Record microphone" }, true, draft.config.mic);
                self.dropdown(MicFile, "Separate audio", draft.config.mic, &draft);
                self.slider(OwnVolume, "Notification sounds", &draft, None);
            }
            HOTKEYS => {
                self.link(RecordKey, "Start or stop recording", &draft.label(RecordKey));
                self.link(SaveKey, "Save replay", &draft.label(SaveKey));
                self.link(ShotKey, "Take a screenshot", &draft.label(ShotKey));
                self.link(MicKey, "Turn microphone on or off", &draft.label(MicKey));
                self.link(DiscordKey, "Copy last clip for Discord", &draft.label(DiscordKey));
                self.link(OnOffKey, "Turn Aurora Vision on or off", &draft.label(OnOffKey));
            }
            APP => {
                self.recorders();
                self.link(Browse, "Save to", &draft.config.output.display().to_string());
                self.switch(DesktopFolder, "Own folder for desktop clips", true, draft.config.desktop_folder);
                self.dropdown(DiscordFormat, "Discord copies", true, &draft);
                let usable = !status::APP.is_empty();
                self.switch(Status, "Discord status", usable, usable && draft.config.discord_status);
                self.switch(Boost, "High priority when busy", true, draft.config.boost);
                self.switch(Startup, "Start with Windows", true, draft.config.autostart);
                self.switch(Auto, "Turn on and off with games", true, draft.config.auto_on_off);
                self.update();
            }
            HELP => {
                self.link(Report, "Report a bug", "Open GitHub");
                self.link(Log, "Log file", "Show in folder");
                self.link(Discord, "Project page", "Open GitHub");
                self.link(Donate, "License", "View MIT license");
                let thanks = "Aurora Vision by Aurora Technologies. Built on an MIT-licensed recorder core.";
                self.text(thanks, [LEFT + INSET, 388, right - INSET, 444], SMALL, HINT, DT_WORDBREAK);
            }
            _ => {}
        }

        if self.at.footer {
            self.fill([0, self.at.height - 68, self.at.width + 1, self.at.height + 1], BACK);
            self.fill([0, self.at.height - 68, self.at.width + 1, self.at.height - 67], LINE);
            self.footer();
        }

        // The page fades in after it opens.
        let faded = 1.0 - ease(self.form.fade.get());
        if faded > 0.01 {
            unsafe {
                let mut brush = std::ptr::null_mut();
                let alpha = (faded * 255.0).round().clamp(0.0, 255.0) as u32;
                GdipCreateSolidFill(alpha << 24 | BACK, &mut brush);
                let bottom = if self.at.footer { self.at.height - 68 } else { self.at.height };
                GdipFillRectangleI(self.graphics, brush as _, 0, self.px(HEADER_HEIGHT), wide, self.px(bottom - HEADER_HEIGHT));
                GdipDeleteBrush(brush as _);
            }
        }
        if let (true, Some(item)) = (self.form.keyboard.get(), self.form.focus.get()) {
            let [l, t, r, b] = self.at.area(item);
            self.round([l - 3, t - 2, r + 3, b + 2], 10, TEXT, false);
        }
        if let (true, Some(item), true) = (page == HELP && !self.form.gallery(), self.form.resting.get().0, self.form.resting.get().1) {
            self.explain(item);
        }
    }

    /// A small box with what a setting does, under its name, or above it when there is no room.
    fn explain(&self, item: Item) {
        const PAD: i32 = 12;
        let Some(text) = about(item) else { return };
        let running = match &*self.form.others.borrow() {
            Others::Apps(apps) => apps.join(", "),
            Others::Xbox => "Xbox recording".into(),
            Others::Nvidia => "NVIDIA overlay".into(),
            Others::Nobody => "no other recorder".into(),
        };
        let text = &if item == Recorders { format!("{text} Running now: {running}.") } else { text.into() };
        let [l, t, _, b] = self.at.name_area(item);
        let mut size = RECT { right: self.px(320), ..Default::default() };
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            SelectObject(self.dc, self.form.fonts.get()[SMALL].into());
            DrawTextW(self.dc, &mut wide, &mut size, DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX);
        }
        // Rounded up, or the last word may not fit.
        let [width, height] = [size.right, size.bottom].map(|n| n * 96 / self.form.dpi.get() + 2);
        let box_height = height + 2 * PAD - 4;
        let top = if b + 6 + box_height > self.at.height - 6 { t - 6 - box_height } else { b + 6 };
        let area = [l, top, l + width + 2 * PAD, top + box_height];
        self.round(area, 10, 0x202026, true);
        self.round(area, 10, LINE, false);
        self.text(text, [l + PAD, top + PAD - 2, l + PAD + width, top + PAD + height], SMALL, TEXT, DT_WORDBREAK);
    }

    /// What can be done with the chosen clips.
    fn choices(&self, chosen: &[PathBuf]) {
        let line = DT_VCENTER | DT_SINGLELINE;
        let [all, stop, delete] = [SelectAll, SelectStop, DeleteSelected].map(|i| self.at.area(i));
        self.text(&format!("{} selected", chosen.len()), [LEFT, all[1], all[0] - 12, all[3]], PLAIN, TEXT, line | DT_LEFT);
        let light = |item| if self.hover(item) { DIM } else { WHITE };
        self.text(if chosen.len() < self.form.clips.borrow().len() { "Select all" } else { "Select none" }, all, PLAIN, light(SelectAll), CENTER);
        self.text("Cancel", stop, PLAIN, light(SelectStop), CENTER);
        let (text, rgb, back) = match () {
            _ if chosen.is_empty() => ("Delete", HINT, 0x1B1B1F),
            _ if self.form.sure.get() => ("Delete forever?", WHITE, 0x3A3A40),
            _ => ("Delete", ERROR, if self.hover(DeleteSelected) { SELECTED } else { 0x1F1F24 }),
        };
        self.round(delete, 10, back, true);
        self.round(delete, 10, if chosen.is_empty() { SEP } else { LINE }, false);
        self.text(text, delete, PLAIN, rgb, CENTER);
    }

    fn footer(&self) {
        if let Some(chosen) = &*self.form.chosen.borrow() {
            return self.choices(chosen);
        }
        let error = self.form.error.borrow();
        if !error.is_empty() {
            self.text(&error, [LEFT, self.at.height - 58, self.at.area(Cancel)[0] - 16, self.at.height - 14], SMALL, ERROR, DT_WORDBREAK | DT_END_ELLIPSIS | DT_VCENTER);
        }
        if !self.form.changed() {
            return;
        }
        let cancel = self.at.area(Cancel);
        let cancel_hover = self.hover(Cancel);
        if cancel_hover {
            self.round(cancel, 10, SELECTED, true);
        } else {
            self.round(cancel, 10, 0x1F1F24, true);
        }
        self.round(cancel, 10, if cancel_hover { 0x4A4A52 } else { LINE }, false);
        self.text("Cancel", cancel, PLAIN, if cancel_hover { WHITE } else { TEXT }, CENTER);
        self.soft(self.at.area(Save), 10, if self.hover(Save) { BRIGHT } else { SOFT });
        self.text("Save", self.at.area(Save), PLAIN, ON_PRIMARY, CENTER);
    }
}
