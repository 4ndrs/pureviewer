use eframe::egui::{self, Event, PointerButton, ViewportCommand, ViewportId};

// Keep the viewer's normal hit testing. Intercept its StartDrag requests
// before winit can substitute NSApp.currentEvent for the original mouseDown.
pub fn install(ctx: &egui::Context, start: impl FnMut(u64) + Send + Sync + 'static) {
    ctx.add_plugin(WindowDrag {
        viewport: ViewportId::ROOT,
        press: None,
        start,
    });
}

struct WindowDrag<F> {
    viewport: ViewportId,
    press: Option<Press>,
    start: F,
}

struct Press {
    viewport: ViewportId,
    token: u64,
    pos: egui::Pos2,
    eligible: bool,
    moved: bool,
}

impl<F: FnMut(u64) + Send + Sync + 'static> egui::Plugin for WindowDrag<F> {
    fn debug_name(&self) -> &'static str {
        "macOS window dragging"
    }

    fn input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        self.viewport = input.viewport_id;
        let mut saw_press = false;
        for event in &input.events {
            if let Event::PointerButton {
                button: PointerButton::Primary,
                pressed: true,
                pos,
                ..
            } = *event
            {
                // StartDrag has no press identifier. A request from the
                // first press must never turn a later pan into a move.
                if saw_press {
                    self.press = None;
                    return;
                }
                saw_press = true;
                self.press =
                    crate::file_drag::press_token(pos, input.viewport()).map(|token| Press {
                        viewport: self.viewport,
                        token,
                        pos,
                        eligible: false,
                        moved: false,
                    });
                continue;
            }
            let Some(press) = self.press.as_mut().filter(|p| p.viewport == self.viewport) else {
                continue;
            };
            match *event {
                Event::PointerButton {
                    button: PointerButton::Primary,
                    pressed: false,
                    ..
                }
                | Event::WindowFocused(false)
                | Event::PointerGone => self.press = None,
                Event::PointerMoved(pos) => {
                    press.moved |=
                        press.pos.distance(pos) > ctx.options(|o| o.input_options.max_click_dist);
                }
                _ => {}
            }
        }
    }

    fn output_hook(&mut self, ctx: &egui::Context, output: &mut egui::FullOutput) {
        let Some(viewport) = output.viewport_output.get_mut(&self.viewport) else {
            return;
        };
        let before = viewport.commands.len();
        viewport
            .commands
            .retain(|c| *c != ViewportCommand::StartDrag);
        if let Some(press) = &mut self.press
            && press.viewport == self.viewport
        {
            press.eligible |= viewport.commands.len() != before;
            if press.eligible && press.moved {
                (self.start)(press.token);
                // AppKit may consume mouse-up. The pass has already ended,
                // so the context's current viewport can be the root instead.
                ctx.input_mut_for(press.viewport, |i| i.pointer = Default::default());
                self.press = None;
            }
        }
    }
}
