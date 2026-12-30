use super::*;

impl Gallery {
    pub(in crate::gallery) fn paint_mode(&self, ctx: &egui::Context) {
        let bounds = button(ctx.content_rect());
        let center = bounds.center();
        let p = ctx.layer_painter(egui::LayerId::background());
        let v = &ctx.global_style().visuals;
        let hover = ctx.input(|i| {
            i.pointer
                .hover_pos()
                .is_some_and(|pos| bounds.contains(pos))
        });
        let fill = if hover {
            v.widgets.hovered.bg_fill
        } else {
            crate::appearance::floating_control_fill(v)
        };
        p.circle(center, 18. - v.window_stroke.width, fill, v.window_stroke);
        let stroke = (1.6, v.strong_text_color());
        if self.folders.active {
            for x in [-4.6, 4.6] {
                for y in [-4.6, 4.6] {
                    p.rect_stroke(
                        Rect::from_center_size(center + vec2(x, y), Vec2::splat(6.6)),
                        1.4,
                        stroke,
                        egui::StrokeKind::Middle,
                    );
                }
            }
        } else {
            folder_icon(&p, center, 9., stroke.1, false);
        }
    }

    pub(super) fn paint_listing(
        &self,
        ctx: &egui::Context,
        grid: &Grid,
        session: &Session,
        visible: Range<usize>,
    ) -> egui::Painter {
        let browser = &self.folders;
        let painter = ctx.layer_painter(egui::LayerId::background());
        let style = ctx.global_style();
        for n in visible {
            let rect = grid.tile(n, browser.offset);
            let tile_painter = painter.with_clip_rect(rect.intersect(grid.window));
            let highlight =
                (n == browser.selected).then(|| grid.highlight(rect, painter.pixels_per_point()));
            match browser.cells.get(n).unwrap() {
                Cell::Up => paint_up(&tile_painter, rect, browser.here.parent().unwrap()),
                Cell::Folder(f) => {
                    self.paint_folder(&tile_painter, rect, session, f, n % grid.columns == 0)
                }
                Cell::File(i) => {
                    self.tiles.paint(
                        &tile_painter,
                        &style.visuals,
                        rect,
                        (
                            session.occurrence(i),
                            crate::video::format(session.image(i)).is_some(),
                        ),
                        highlight,
                        self.scrollbar.defer_until,
                    );
                    continue;
                }
            }
            if let Some(outer) = highlight {
                tile_painter.rect_stroke(
                    outer,
                    0.,
                    (2., Color32::LIGHT_GRAY),
                    egui::StrokeKind::Inside,
                );
            }
        }
        if browser.cells.len() <= usize::from(browser.here != browser.root) {
            painter.text(
                grid.window.center(),
                Align2::CENTER_CENTER,
                "No matches",
                FontId::proportional(16.),
                style.visuals.text_color(),
            );
        }
        painter
    }

    fn paint_folder(
        &self,
        p: &egui::Painter,
        r: Rect,
        session: &Session,
        folder: &Folder,
        left: bool,
    ) {
        let x = r.left() + 0.65 * r.width();
        let y = r.center().y;
        for (n, &i) in folder.covers.iter().enumerate() {
            let dest = match (n, folder.covers.len()) {
                (_, 1) => r,
                (0, _) => r.with_max_x(x - 1.),
                (_, 2) => r.with_min_x(x + 1.),
                (1, _) => r.with_min_x(x + 1.).with_max_y(y - 1.),
                _ => r.with_min_x(x + 1.).with_min_y(y + 1.),
            };
            let painter = p.with_clip_rect(dest.intersect(p.clip_rect()));
            let tile =
                Rect::from_center_size(dest.center(), Vec2::splat(dest.width().max(dest.height())));
            self.tiles.paint(
                &painter,
                &p.ctx().global_style().visuals,
                tile,
                (session.occurrence(i), false),
                None,
                self.scrollbar.defer_until,
            );
        }
        let mut shade = egui::Mesh::default();
        for (h, alpha) in [(0.56, 0), (0.73, 111), (1., 235)] {
            for x in [r.left(), r.right()] {
                shade.colored_vertex(
                    pos2(x, r.top() + h * r.height()),
                    Color32::from_black_alpha(alpha),
                );
            }
        }
        shade.indices.extend([0, 1, 2, 2, 1, 3, 2, 3, 4, 4, 3, 5]);
        p.add(shade);
        let size = (r.width() * 0.09).clamp(12., 17.);
        let inset = r.width() * 0.065;
        let y = r.bottom() - inset - size * 0.55;
        let mut x = r.left() + if left { 45. } else { inset };
        let end = p
            .text(
                pos2(r.right() - inset, y),
                Align2::RIGHT_CENTER,
                grouped_count(folder.count),
                FontId::proportional(size * 0.83),
                Color32::from_white_alpha(225),
            )
            .left()
            - size * 0.5;
        if end - x > size * 6. {
            folder_icon(
                p,
                pos2(x + size * 0.55, y),
                size * 0.55,
                Color32::WHITE,
                true,
            );
            x += size * 1.65;
        }
        label(p, &folder.path, pos2(x, y), size, end - x, false);
    }
}

fn label(p: &egui::Painter, path: &Path, at: Pos2, size: f32, width: f32, center: bool) {
    let name = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy();
    let mut job = egui::text::LayoutJob::simple_singleline(
        name.into_owned(),
        FontId::proportional(size),
        Color32::WHITE,
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.));
    let galley = p.layout_job(job);
    let align = if center {
        Align2::CENTER_CENTER
    } else {
        Align2::LEFT_CENTER
    };
    let pos = align.anchor_size(at, galley.size()).min;
    p.galley(pos, galley, Color32::WHITE);
}

fn folder_icon(p: &egui::Painter, c: Pos2, w: f32, color: Color32, filled: bool) {
    let a = c - vec2(w, w * 0.72);
    let b = c + vec2(w, w * 0.72);
    if filled {
        p.rect_filled(Rect::from_min_max(a, b - vec2(w, 0.)), 2., color);
        p.rect_filled(Rect::from_min_max(a + vec2(0., w * 0.28), b), 2., color);
    } else {
        p.add(egui::Shape::closed_line(
            vec![
                a,
                a + vec2(w * 0.78, 0.),
                a + vec2(w * 1.05, w * 0.3),
                pos2(b.x, a.y + w * 0.3),
                b,
                pos2(a.x, b.y),
            ],
            (1.6, color),
        ));
    }
}

fn paint_up(p: &egui::Painter, r: Rect, parent: &Path) {
    p.rect_filled(r, 0., Color32::from_rgb(39, 40, 46));
    let w = r.width() * 0.081;
    let c = r.center() - vec2(0., w);
    let top = c - vec2(0., w);
    let stroke = (w * 0.17, Color32::WHITE);
    p.line_segment([top, c + vec2(0., w)], stroke);
    p.add(egui::Shape::line(
        vec![
            c - vec2(w * 0.88, 0.1 * w),
            top,
            c + vec2(w * 0.88, -0.1 * w),
        ],
        stroke,
    ));
    label(
        p,
        parent,
        r.center() + vec2(0., 2. * w),
        (0.09 * r.width()).clamp(12., 17.),
        r.width() * 0.78,
        true,
    );
}
