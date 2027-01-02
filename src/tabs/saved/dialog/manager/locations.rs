use super::*;
use std::collections::{HashMap, HashSet};
use std::path::Path;

const PAGE_SIZE: usize = 6;

enum Kind {
    Path,
    Folder,
    Recursive,
    Child(String),
    Files(Vec<String>),
}

struct Source {
    path: String,
    kind: Kind,
    hit: bool,
    names: Vec<usize>,
    page: usize,
    expanded: bool,
    file_hit: bool,
}

impl Source {
    fn new(path: &Path, kind: Kind) -> Self {
        Self {
            path: path.display().to_string(),
            kind,
            hit: false,
            names: vec![],
            page: 0,
            expanded: false,
            file_hit: false,
        }
    }

    fn icon(&self, painter: &egui::Painter, center: egui::Pos2, color: Color32) {
        let stroke = (1.2, color);
        let outline = |x, y, w, h| {
            painter.rect_stroke(
                Rect::from_center_size(center + vec2(x, y), vec2(w, h)),
                1.,
                stroke,
                egui::StrokeKind::Middle,
            );
        };
        match self.kind {
            Kind::Files(_) => {
                outline(1., -1., 7., 9.);
                painter.add(egui::Shape::line(
                    vec![
                        center + vec2(-5., -3.),
                        center + vec2(-5., 6.),
                        center + vec2(2., 6.),
                    ],
                    stroke,
                ));
            }
            Kind::Path => {
                painter.circle_stroke(center - vec2(0., 2.), 4., stroke);
                painter.circle_filled(center - vec2(0., 2.), 1.3, color);
                painter.add(egui::Shape::line(
                    vec![
                        center + vec2(-3., 1.),
                        center + vec2(0., 6.),
                        center + vec2(3., 1.),
                    ],
                    stroke,
                ));
            }
            _ => {
                outline(0., 1., 12., 8.);
                painter.line_segment([center + vec2(-5., -5.), center + vec2(-1., -5.)], stroke);
                painter.line_segment([center + vec2(-6., -1.), center + vec2(6., -1.)], stroke);
            }
        }
    }

    fn role(&self, short: bool) -> String {
        match &self.kind {
            Kind::Path => if short { "Path" } else { "Opened path" }.into(),
            Kind::Folder => if short { "Folder" } else { "Opened folder" }.into(),
            Kind::Child(_) => if short {
                "Subfolder"
            } else {
                "Loaded subfolder"
            }
            .into(),
            Kind::Recursive => if short {
                "Recursive"
            } else {
                "Recursive folder"
            }
            .into(),
            Kind::Files(files) => {
                let n = files.len();
                let adjective = if short { "" } else { "selected " };
                let suffix = if n == 1 { "" } else { "s" };
                format!("{n} {adjective}file{suffix}")
            }
        }
    }

    fn search(&mut self, q: &str) {
        self.page = 0;
        self.hit = !q.is_empty() && self.path.to_lowercase().contains(q);
        if let Kind::Files(files) = &self.kind {
            self.file_hit = false;
            if !q.is_empty() && !self.hit {
                let (mut hits, rest): (Vec<_>, Vec<_>) = (0..files.len()).partition(|&i| {
                    if q.contains('/') {
                        self.full_name(&files[i]).to_lowercase().contains(q)
                    } else {
                        files[i].to_lowercase().contains(q)
                    }
                });
                self.file_hit = !hits.is_empty();
                self.hit = self.file_hit;
                hits.extend(rest);
                self.names = hits;
            } else {
                self.names = (0..files.len()).collect();
            }
            self.expanded = self.file_hit;
        }
    }

    fn full_name(&self, file: &str) -> String {
        Path::new(&self.path).join(file).display().to_string()
    }

    fn show(&mut self, ui: &mut Ui, query: &str) {
        let dark = ui.visuals().dark_mode;
        let accent = if dark {
            Color32::from_rgb(152, 203, 255)
        } else {
            Colors::new(false).blue
        };
        ui.spacing_mut().interact_size.y = 19.;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(15., 16.), Sense::hover());
            self.icon(ui.painter(), rect.center(), accent);
            ui.label(RichText::new(self.role(false)).size(14.));
        });
        let path = if self.path.is_empty() {
            "."
        } else {
            &self.path
        };
        let secondary = if dark {
            Color32::from_rgb(221, 221, 224)
        } else {
            Color32::from_gray(60)
        };
        wrapped(ui, path, query, secondary);
        if let Kind::Child(root) = &self.kind {
            wrapped(
                ui,
                &format!("Found under {root}"),
                "",
                ui.visuals().weak_text_color(),
            );
        }
        if let Kind::Files(files) = &self.kind {
            if disclosure(ui, accent, self.expanded) {
                self.expanded = !self.expanded;
            }
            if self.expanded {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.;
                    ui.add_space(12.);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.;
                        for &i in &self.names[page(ui, self.names.len(), &mut self.page, 12)] {
                            let full;
                            let label = if self.file_hit && query.contains('/') {
                                full = Path::new(&self.path).join(&files[i]).display().to_string();
                                &full
                            } else {
                                &files[i]
                            };
                            wrapped(ui, label, query, ui.visuals().text_color());
                        }
                    });
                });
            }
        }
    }
}

fn wrapped(ui: &mut Ui, text: &str, query: &str, color: Color32) {
    let mut job = marked(text, query, FontId::proportional(13.), color);
    for section in &mut job.sections {
        section.format.line_height = Some(18.);
    }
    ui.add(egui::Label::new(job).wrap().selectable(true));
}

fn disclosure(ui: &mut Ui, color: Color32, expanded: bool) -> bool {
    let label = "File names";
    let galley = ui
        .painter()
        .layout_no_wrap(label.into(), FontId::proportional(13.), color);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 13., 19.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::Role::DisclosureTriangle,
            ui.is_enabled(),
            expanded,
            label,
        )
    });
    let center = rect.left_center() + vec2(4., 0.);
    let offsets = if expanded {
        [vec2(-4., -3.), vec2(4., -3.), vec2(0., 4.)]
    } else {
        [vec2(-3., -4.), vec2(4., 0.), vec2(-3., 4.)]
    };
    ui.painter().add(egui::Shape::convex_polygon(
        offsets.map(|v| center + v).to_vec(),
        color,
        egui::Stroke::NONE,
    ));
    ui.painter().galley(
        rect.left_center() + vec2(12., -galley.size().y / 2.),
        galley,
        color,
    );
    if response.clicked_by(egui::PointerButton::Primary) {
        response.request_focus();
    }
    if response
        .focused_via()
        .is_some_and(|via| via != egui::FocusDirection::None)
    {
        ui.painter().rect_stroke(
            rect.expand2(vec2(4., 2.)),
            4.,
            (1.5, color),
            egui::StrokeKind::Outside,
        );
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn page(ui: &mut Ui, total: usize, start: &mut usize, size: usize) -> std::ops::Range<usize> {
    *start = (*start).min(total.saturating_sub(1) / size * size);
    if total > size {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(*start > 0, Role::Secondary.button(Button::new("Previous")))
                .clicked()
            {
                *start -= size;
            }
            ui.label(format!(
                "{}–{} of {}",
                *start + 1,
                (*start + size).min(total),
                total
            ));
            if ui
                .add_enabled(
                    *start + size < total,
                    Role::Secondary.button(Button::new("Next")),
                )
                .clicked()
            {
                *start += size;
            }
        });
    }
    *start..(*start + size).min(total)
}

#[derive(PartialEq)]
struct Revision {
    inputs: (usize, usize),
    session: Option<u64>,
    loading: bool,
}

#[derive(Default)]
pub(super) struct Locations {
    key: Option<Revision>,
    recursive: HashMap<usize, std::path::PathBuf>,
    seen: HashSet<std::path::PathBuf>,
    inspected: usize,
    revision: usize,
    direct: usize,
    sources: Vec<Source>,
    matches: Vec<usize>,
    others: Vec<usize>,
    query: String,
    page: usize,
    total: usize,
    groups: usize,
}

impl Locations {
    pub(super) fn update(&mut self, tab: crate::tabs::TabDetails<'_>) {
        let opening = tab.opening;
        let key = Revision {
            inputs: opening.input_revision(),
            session: tab.session.map(|s| s.session_id),
            loading: opening.started_at().is_some(),
        };
        if self.key.as_ref() == Some(&key) {
            self.discover(tab.session);
            return;
        }
        let preserve = self
            .key
            .as_ref()
            .is_some_and(|old| old.inputs.0 == key.inputs.0 && old.session == key.session);
        let page = self.page;
        let query = std::mem::take(&mut self.query);
        *self = Self {
            key: Some(key),
            ..Default::default()
        };
        let Some(inputs) = &opening.inputs else {
            return;
        };
        let mut folders = opening.folder_inputs().peekable();
        let mut groups = HashMap::new();
        for (i, path) in inputs.input_paths().enumerate() {
            let depth_zero = opening.depth_zero_folder(i);
            if depth_zero == Some(true) {
                self.sources.push(Source::new(path, Kind::Folder));
            } else if let Some((_, depth)) = folders.next_if(|(n, _)| *n == i) {
                let kind = if !depth.lists_directory(1) {
                    Kind::Folder
                } else {
                    Kind::Recursive
                };
                if matches!(kind, Kind::Recursive) {
                    self.recursive.insert(i, path.clone());
                }
                self.sources.push(Source::new(path, kind));
            } else if !opening.input_unavailable(i)
                && opening.started_at().is_none()
                && tab.session.is_some_and(|session| {
                    depth_zero == Some(false) || session.is_file_input(i, path)
                })
                && let (Some(parent), Some(name)) = (path.parent(), path.file_name())
            {
                let index = *groups.entry(parent).or_insert_with(|| {
                    let i = self.sources.len();
                    self.sources.push(Source::new(parent, Kind::Files(vec![])));
                    i
                });
                if let Kind::Files(files) = &mut self.sources[index].kind {
                    files.push(name.to_string_lossy().into_owned());
                    self.total += 1;
                }
            } else {
                self.sources.push(Source::new(path, Kind::Path));
            }
        }
        self.groups = groups.len();
        self.direct = self.sources.len();
        self.reorder(&query);
        if preserve {
            self.page = page;
        }
        self.discover(tab.session);
    }

    fn discover(&mut self, session: Option<&crate::session::Session>) {
        let Some(session) = session else {
            return;
        };
        if self.recursive.is_empty() {
            return;
        }
        // Only descendants depend on changing image paths. Keep the direct
        // groups, their disclosure states and the current inspector page.
        if self.revision != session.path_revision() {
            self.revision = session.path_revision();
            self.inspected = 0;
            self.sources.truncate(self.direct);
            self.matches.retain(|&i| i < self.direct);
            self.others.retain(|&i| i < self.direct);
            self.seen.clear();
        }
        if self.inspected == session.source_count() {
            return;
        }
        for (input, path) in session.discovered_paths(self.inspected) {
            let Some(root) = self.recursive.get(&input) else {
                continue;
            };
            let Some(parent) = path.parent() else {
                continue;
            };
            if parent == root || !parent.starts_with(root) || self.seen.contains(parent) {
                continue;
            }
            self.seen.insert(parent.to_owned());
            let mut source = Source::new(parent, Kind::Child(root.display().to_string()));
            source.search(&self.query);
            let index = self.sources.len();
            if source.hit {
                self.matches.push(index);
            } else {
                self.others.push(index);
            }
            self.sources.push(source);
        }
        self.inspected = session.source_count();
    }

    fn first(&self) -> Option<&usize> {
        self.matches.first().or_else(|| self.others.first())
    }
    pub(super) fn search(&mut self, query: &str) {
        if query != self.query {
            self.reorder(query);
        }
    }
    fn reorder(&mut self, query: &str) {
        self.query = query.to_owned();
        self.page = 0;
        for source in &mut self.sources {
            source.search(query);
        }
        (self.matches, self.others) = (0..self.sources.len()).partition(|&i| self.sources[i].hit);
    }
    pub(super) fn matched(&self) -> bool {
        !self.matches.is_empty()
    }
    pub(super) fn icon(&self, painter: &egui::Painter, start: egui::Pos2, color: Color32) -> f32 {
        if let Some(&i) = self.first() {
            self.sources[i].icon(painter, start + vec2(7., 0.), color);
            19.
        } else {
            0.
        }
    }

    pub(super) fn path(&self) -> Option<&str> {
        self.first().map(|&i| self.sources[i].path.as_str())
    }

    pub(super) fn summary(&self, row: &crate::tabs::Row, depth: usize) -> (String, String) {
        let Some(&i) = self.first() else {
            return (row.contents(), String::new());
        };
        if !self.matched() && self.groups > 1 && self.groups == self.sources.len() {
            return (
                format!("{} files from {} folders", self.total, self.groups),
                String::new(),
            );
        }
        let source = &self.sources[i];
        let path = Path::new(&source.path);
        if source.path.is_empty() {
            return (
                if let Kind::Files(files) = &source.kind
                    && source.file_hit
                {
                    files[source.names[0]].clone()
                } else {
                    ".".into()
                },
                source.role(true),
            );
        }
        let mut parts: Vec<_> = path
            .iter()
            .rev()
            .take(depth + 1)
            .map(|p| p.to_string_lossy())
            .collect();
        parts.reverse();
        let mut label = if parts.first().is_some_and(|p| p == "/") {
            source.path.clone()
        } else {
            parts.join(" / ")
        };
        if source.hit && !label.to_lowercase().contains(&self.query) {
            label = if let Kind::Files(files) = &source.kind
                && source.file_hit
            {
                let file = &files[source.names[0]];
                if self.query.contains('/') {
                    source.full_name(file)
                } else {
                    file.clone()
                }
            } else {
                source.path.clone()
            };
        }
        (label, source.role(true))
    }
    pub(super) fn show(&mut self, ui: &mut Ui) {
        if self.sources.is_empty() {
            return;
        }
        ui.label(RichText::new("Locations").size(13.).weak());
        ui.add_space(2.);
        let colors = Colors::new(ui.visuals().dark_mode);
        egui::Frame::new()
            .fill(colors.surface)
            .stroke((1., colors.line))
            .corner_radius(10)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let range = page(ui, self.sources.len(), &mut self.page, PAGE_SIZE);
                for (n, &i) in self
                    .matches
                    .iter()
                    .chain(&self.others)
                    .skip(range.start)
                    .take(range.len())
                    .enumerate()
                {
                    if n > 0 {
                        ui.add_space(6.);
                        ui.separator();
                        ui.add_space(6.);
                    }
                    self.sources[i].show(ui, &self.query);
                }
            });
        ui.add_space(12.);
    }
}

// Lowercasing can expand a character. Map the folded match back to whole glyphs.
pub(super) fn marked(text: &str, q: &str, font: FontId, color: Color32) -> egui::text::LayoutJob {
    let normal = egui::TextFormat::simple(font, color);
    let mut job = egui::text::LayoutJob::default();
    if !q.is_empty()
        && let Some(start) = text.to_lowercase().find(q)
    {
        let mut offset = 0;
        let mut left = None;
        for (i, c) in text.char_indices() {
            offset += c.to_lowercase().map(char::len_utf8).sum::<usize>();
            if offset > start {
                left.get_or_insert(i);
            }
            if offset >= start + q.len() {
                let left = left.unwrap();
                let end = i + c.len_utf8();
                job.append(&text[..left], 0., normal.clone());
                job.append(
                    &text[left..end],
                    0.,
                    egui::TextFormat {
                        background: Color32::from_rgb(255, 215, 112),
                        color: Color32::BLACK,
                        ..normal.clone()
                    },
                );
                job.append(&text[end..], 0., normal);
                return job;
            }
        }
    }
    job.append(text, 0., normal);
    job
}
