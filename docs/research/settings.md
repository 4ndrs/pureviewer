# Finding Settings in PureViewer

[Issue #132](https://github.com/4ndrs/pureviewer/issues/132) · Design study at `9d497f5` · Owner selected B · Categories with the nearby-image strip

Open [the throwaway prototype](settings-prototype.html) from this checkout. It opens on B, the layout chosen for [#224](https://github.com/4ndrs/pureviewer/issues/224). Use ← and → or the floating arrows to switch layouts. Close Settings, press G to switch between the gallery and image view, then right-click → **Settings…**. Only this menu item works. Save changes sample values in memory. Reloading restores defaults. Images are static, including the gallery gaps. No preferences, images or network shares are accessed outside these local examples.

**Try it cold.** Find how to open the next two images faster and keep one previous image ready. Can you tell what this might cost over a mounted share? Save, reopen and reset both counts to zero. Repeat at 360 × 420 logical pixels and 200% browser zoom. Switch between Loading, Gallery and Folders. The frame, category controls and footer should stay in place. Only the selected category’s contents scroll. Check that long labels wrap and Cancel and Save stay reachable.

| Layout | Strength | Cost |
| --- | --- | --- |
| A · One page | Counts, cost and reset are immediately visible. | Extra settings push later groups below the fold. |
| B · Categories | The strip illustrates which neighbors might load. Each side shows up to three examples. | The user must associate “Loading” with browsing speed. |
| C · Quick find | Typing “nearby” or “prefetch” finds the same row. | Counts and explanations require expansion. Search adds another input mode. |

**Design choice.** Use B to make the groups visible and illustrate loading nearby images. Add **Settings…** as a top-level row in the image, gallery and empty-window context menus. Offer Command+, on macOS and Ctrl+, on Linux. Keep unmodified comma for animation stepping. Keep the existing Background submenu, Options and all shortcuts. Use a sidebar at regular widths and tabs in narrow windows.

## What belongs where

The [preferences store](../../src/preferences.rs), [menus](../../src/menu.rs) and [usage guide](../usage.md) describe the current behavior.

| Where today | Behavior and saved defaults |
| --- | --- |
| Configuration file only | `prefetch_forward` and `prefetch_backward` are independent nonnegative counts, both 0. `memory_budget_mib` is a positive integer, initially 512. The budget is shared within one process. |
| Background | `background` defaults to black. `background_color` retains the last custom color, initially `#000000`. Other windows pick up changes on focus. |
| Options | `show_file_info` defaults to false. I also toggles it. `remember_recent_images` defaults to true. Disabling it clears history and stops recording across instances. Clear Recent Images is a separate immediate action. |
| Gallery | +/− and modified scroll save `thumbnail_size`, initially 256 logical pixels among 128, 192, 256, 320, 384 and 512. A floating resize saves `gallery_window_size` in logical points. With no saved size, request 85% of the usable display. |
| Sort by | Only a single directory saves `directory_sort`, initially Original order. A selection’s order, reshuffling and a launch override are session choices. |
| Immediate actions | Keep opening, navigation, search, refresh, copying, rotation, sizing, zoom, fullscreen, playback, About and closing within reach. These remain outside Settings. |

Gallery includes thumbnail size in #224. The separate spacing control previews [#109](https://github.com/4ndrs/pureviewer/issues/109) at 4, 8 and 16 points, starting at today's compact gap. Reserve room in Gallery for [#112](https://github.com/4ndrs/pureviewer/issues/112) if animation proves viable. Keep still frames and play markers by default.

## Interaction and saving

- Follow the [About modal](../../src/menu/about.rs). Close the invoking menu, focus the dialog, cycle Tab and Shift+Tab inside it, use Up and Down for counts and Enter or Space on buttons. Escape closes one open choice list first, then cancels the draft on a fresh press. Ignore repeats. An outside click closes an unchanged dialog and leaves a draft open. Restore focus to the prior viewer or search field without changing search, fullscreen, selection, zoom or pan.
- Consume keys, wheel, pointer, drags and drops through the dismissal frame. Guard raw drops early in [the viewer](../../src/main.rs), before replacement. Preserve system window commands. Use logical point sizing, a scrolling body and fixed actions. Check actual scaling, keyboard focus and physical input separately on macOS and Wayland.
- Read saved defaults on open. Show **Off** when both counts are zero. Reset only these counts. Prefetch follows navigation order including wraparound, skips single-image mode and can retain fewer images under pressure. Validate against the store’s integer and byte conversion limits.
- Stage edits until Save so typing a number never starts reads. Apply nearby counts and thumbnail size to this window on Save. Update outstanding neighbor work and preserve selection, view and scroll position. Other windows pick up changes on focus. New windows start with saved values. Only the shared image memory budget requires a process restart. Folder order applies to the next single directory, preserving command-line overrides and the current collection. Existing quick controls still save as today.
- Add a single locked store update for changed keys. Re-read and validate under lock, preserve unrelated keys and comments, detect concurrent edits to the same fields, and use the existing temporary file replacement. Report errors in place and keep the draft. Never overwrite malformed preferences. The prototype omits real I/O, conflict handling and restart simulation.
