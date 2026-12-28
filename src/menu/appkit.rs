//! Track an AppKit menu asynchronously, retaining its exact command snapshot.
use super::*;
use serde_json::json;

unsafe extern "C" {
    fn pureviewer_context_popup(data: *const u8, len: usize, dark: bool) -> u64;
    fn pureviewer_context_result(ticket: u64) -> i64;
}

pub(super) struct Pending {
    ticket: u64,
    commands: Vec<Action>,
}

impl Pending {
    pub(super) fn poll(&self, ctx: &Context) -> Option<Option<Action>> {
        // AppKit runs on this thread. -2 means tracking, -1 means dismissed.
        // SAFETY: polling on the AppKit thread only reads the matching ticket.
        let result = unsafe { pureviewer_context_result(self.ticket) };
        if result == -2 {
            ctx.request_repaint_after(std::time::Duration::from_millis(32));
            return None;
        }
        let choice = self.commands.get(result as usize).copied();
        Some(choice)
    }
}

pub(super) fn start<'a>(
    ctx: &Context,
    items: &[(Entry, &str, &str, bool)],
    choices: impl Fn(Submenu) -> &'a [(Action, &'a str, Option<bool>)],
    bindings: &Bindings,
    can_pin: bool,
) -> Pending {
    let mut commands = vec![];
    let mut index = |command| {
        commands.push(command);
        (commands.len() - 1) as i64
    };
    let mut rows = vec![];
    for &(entry, title, hint, separator) in items {
        if separator {
            rows.push(json!({}));
        }
        let mut row = json!({"name":title,"hint":hint});
        match entry {
            Entry::Run(action) => row["id"] = json!(index(action)),
            Entry::Disabled => row["id"] = json!(-1),
            Entry::Open(submenu) => {
                let mut children = vec![];
                for &(action, label, check) in choices(submenu) {
                    if matches!(
                        action,
                        Action::SetAppearance {
                            requested: Appearance::Auto,
                            ..
                        }
                    ) {
                        children.push(json!({}));
                        children.push(json!({"heading":"Appearance"}));
                    } else if action == Action::ToggleHistory {
                        children.push(json!({}));
                    }
                    let id = if action == Action::TogglePin && !can_pin {
                        -1
                    } else {
                        index(action)
                    };
                    children.push(json!({"id":id,"name":label,"hint":shortcut_hint(bindings,action),"on":check==Some(true)}));
                }
                row["children"] = json!(children);
            }
        }
        rows.push(row);
    }
    let bytes = serde_json::to_vec(&rows).unwrap();
    // The bridge consumes the byte slice synchronously. No borrowed pointers escape.
    let ticket = unsafe {
        pureviewer_context_popup(
            bytes.as_ptr(),
            bytes.len(),
            ctx.global_style().visuals.dark_mode,
        )
    };
    ctx.request_repaint();
    Pending { ticket, commands }
}
