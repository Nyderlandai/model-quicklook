use super::*;

impl App {
    pub(super) fn toolbar(&mut self, ctx: &Context) {
        TopBottomPanel::top("header")
            .exact_height(58.)
            .frame(style::panel(&self.palette, 15, 0))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let y = r.center().y;
                let compact = r.width() < 815.;
                let open = Rect::from_min_size(
                    pos2(r.left(), y - 18.),
                    vec2(if compact { 40. } else { 128. }, 36.),
                );
                if self
                    .palette
                    .button_at(
                        ui,
                        "open",
                        open,
                        Some(Icon::Open),
                        if compact { "" } else { text().open },
                        false,
                        true,
                    )
                    .on_hover_text(text().open_tip)
                    .clicked()
                {
                    self.dialog();
                }
                let p = &self.palette;
                let mut right = r.right();
                let button = |x: f32| Rect::from_center_size(pos2(x - 18., y), Vec2::splat(36.));
                #[cfg(windows)]
                {
                    if p.button_at(
                        ui,
                        "settings",
                        button(right),
                        Some(Icon::Settings),
                        "",
                        self.settings.open,
                        true,
                    )
                    .on_hover_text(text().settings_tip)
                    .clicked()
                    {
                        self.settings.open(&self.loader.cache);
                    }
                    right -= 46.;
                }
                let Some(path) = self.browser.path() else {
                    return;
                };
                let gap = if compact { 36. } else { 40. };
                ui.painter()
                    .vline(right, y - 10.0..=y + 10., Stroke::new(1., p.line));
                right -= 8.;
                let full = p
                    .button_at(
                        ui,
                        "fullscreen",
                        button(right),
                        Some(Icon::Fullscreen),
                        "",
                        false,
                        true,
                    )
                    .on_hover_text(text().fullscreen)
                    .clicked();
                right -= gap;
                let reload = p
                    .button_at(
                        ui,
                        "refresh",
                        button(right),
                        Some(Icon::Reload),
                        "",
                        false,
                        true,
                    )
                    .on_hover_text(text().reload)
                    .clicked();
                right -= gap;
                let count = self.browser.files.len();
                if count > 1 {
                    if p.button_at(
                        ui,
                        "strip",
                        button(right),
                        Some(Icon::Filmstrip),
                        "",
                        self.strip.pinned,
                        true,
                    )
                    .on_hover_text(text().filmstrip)
                    .clicked()
                    {
                        self.strip.pinned = !self.strip.pinned;
                    }
                    right -= gap;
                }
                let missing = self
                    .active
                    .as_ref()
                    .map_or(0, |a| a.model.missing_textures.len());
                if missing > 0 && !self.loading && !self.browser.pending() {
                    let label = format!("{} ({missing})", text().relink);
                    let width = ui
                        .painter()
                        .layout_no_wrap(label.clone(), FontId::proportional(14.), p.text)
                        .size()
                        .x
                        + 20.;
                    let repair =
                        Rect::from_min_size(pos2(right - width - 5., y - 17.), vec2(width, 34.));
                    if p.button_at(
                        ui,
                        "missing-textures",
                        repair,
                        None,
                        &label,
                        self.missing_open,
                        true,
                    )
                    .clicked()
                    {
                        self.missing_open = !self.missing_open;
                    }
                    right = repair.left() - 6.;
                }
                let left = open.right() + 8.;
                let space = (right - left).max(1.);
                let title = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let tooltip = file_name(path);
                let format = format_label(&path.extension().unwrap_or_default().to_string_lossy());
                let mut job = egui::text::LayoutJob::simple_singleline(
                    title,
                    FontId::proportional(15.),
                    p.text,
                );
                let arrows = if count > 1 { 41. } else { 0. };
                let badge = if space > 320. { 55. } else { 0. };
                let number = if count > 1 {
                    format!("{} / {}", self.browser.index + 1, count)
                } else {
                    String::new()
                };
                let position =
                    ui.painter()
                        .layout_no_wrap(number, FontId::proportional(12.5), p.dim);
                let pos_width = if count > 1 && space > 210. {
                    position.size().x + 23.
                } else {
                    0.
                };
                job.wrap.max_width = (space - 2. * arrows - badge - pos_width).clamp(1., 390.);
                job.wrap.break_anywhere = true;
                job.wrap.max_rows = 1;
                let title = ui.painter().layout_job(job);
                let width = (2. * arrows + badge + pos_width + title.size().x).min(space);
                let start = (r.center().x - width / 2.).min(right - width).max(left);
                let mut x = start + arrows;
                if badge > 0. {
                    let area = Rect::from_center_size(pos2(x + 22., y), vec2(44., 23.));
                    ui.painter().rect_filled(area, 6, p.active);
                    ui.painter().text(
                        area.center(),
                        Align2::CENTER_CENTER,
                        format,
                        FontId::proportional(12.),
                        p.accent,
                    );
                    x += badge;
                }
                let name_rect = Rect::from_min_size(pos2(x, y - title.size().y / 2.), title.size());
                ui.painter().galley(name_rect.min, title, p.text);
                ui.interact(name_rect, ui.id().with("file-title"), Sense::hover())
                    .on_hover_text(tooltip);
                if pos_width > 0. {
                    let x = name_rect.right() + 11.;
                    ui.painter()
                        .vline(x, y - 7.0..=y + 7., Stroke::new(1., p.line));
                    ui.painter()
                        .galley(pos2(x + 12., y - position.size().y / 2.), position, p.dim);
                }
                if count > 1 {
                    for (id, step, x, icon, label, enabled) in [
                        (
                            "previous",
                            -1,
                            start + 36.,
                            Icon::Previous,
                            text().previous,
                            self.browser.index > 0,
                        ),
                        (
                            "next",
                            1,
                            start + width,
                            Icon::Next,
                            text().next_model,
                            self.browser.index + 1 < count,
                        ),
                    ] {
                        if p.button_at(ui, id, button(x), Some(icon), "", false, enabled)
                            .on_hover_text(label)
                            .clicked()
                        {
                            self.browser.step(step, ui.input(|i| i.modifiers.ctrl));
                            ctx.request_repaint();
                        }
                    }
                }
                if reload {
                    self.load_current(true, true);
                }
                if full {
                    self.toggle_fullscreen(ctx);
                }
            });
    }

    pub(super) fn status(&self, ctx: &Context) {
        let p = &self.palette;
        TopBottomPanel::bottom("status")
            .exact_height(33.)
            .frame(style::panel(p, 17, 0))
            .show(ctx, |ui| {
                let r = ui.max_rect();
                let pen = ui.painter();
                let mut x = r.left();
                let y = r.center().y;
                let font = FontId::proportional(12.);
                if let Some(a) = &self.active {
                    let us = a.paint_time.load(Ordering::Relaxed);
                    for (n, (key, value)) in [
                        (text().meshes, style::grouped(a.model.meshes.len())),
                        (text().triangles, style::grouped(a.triangles)),
                        (text().tex_count, a.textures.to_string()),
                        (text().frame, format!("{:.0} ms", us as f64 / 1000.)),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        if n == 3 && (us == 0 || r.width() < 640.) {
                            break;
                        }
                        if n != 0 {
                            pen.vline(x, y - 6.0..=y + 6., Stroke::new(1., p.line));
                            x += 14.;
                        }
                        x = pen
                            .text(pos2(x, y), Align2::LEFT_CENTER, key, font.clone(), p.dim)
                            .right()
                            + 6.;
                        x = pen
                            .text(
                                pos2(x, y),
                                Align2::LEFT_CENTER,
                                value,
                                font.clone(),
                                if n == 3 { p.accent } else { p.text },
                            )
                            .right()
                            + 14.;
                    }
                } else {
                    x = pen
                        .text(
                            r.left_center(),
                            Align2::LEFT_CENTER,
                            if self.loading {
                                text().loading
                            } else {
                                text().open_shortcut
                            },
                            font.clone(),
                            p.dim,
                        )
                        .right()
                        + 10.;
                }
                let pending = self.active.as_ref().is_some_and(|a| a.deferred > 0);
                let mut hints = Vec::new();
                if self.peeking {
                    hints.push(text().preview_hint);
                }
                if pending {
                    hints.push(text().loading_textures);
                }
                if self.browser.files.len() > 1 {
                    hints.extend([text().folder_keys, text().control_keys]);
                }
                hints.push(text().navigation);
                let mut right = r.right();
                for hint in hints {
                    let hint = pen.layout_no_wrap(hint.to_owned(), font.clone(), p.dim);
                    if x + hint.size().x > right {
                        break;
                    }
                    right -= hint.size().x;
                    pen.galley(pos2(right, y - hint.size().y / 2.), hint, p.dim);
                    right -= 22.;
                }
            });
    }
}
