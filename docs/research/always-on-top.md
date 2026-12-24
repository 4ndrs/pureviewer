# Always on Top

[Issue #146](https://github.com/4ndrs/pureviewer/issues/146) · Source review at
[9d497f5](https://github.com/4ndrs/pureviewer/tree/9d497f5e676b27b8af780380ba4671dcfc33cfe5).
No native window tests were run for this note.

## Recommendation

Prototype a **macOS-only**, windowed **Always on Top** checkbox in both
the image and gallery context menus. Keep an off switch available if the
window becomes empty or shows an error. The [menu modes] have different
item lists, so adding it beside Fullscreen alone would miss the gallery.

Start each window at Normal. Keep the choice on its viewer across image
changes, gallery switches and focus loss. Turning it off requests Normal.
Clear it on entering fullscreen and leave it off on return. Skip a shortcut
until there is evidence of frequent use. Keep this immediate window action
out of the persistent defaults in [Settings #132](https://github.com/4ndrs/pureviewer/issues/132).

## What the locked stack can do

PureViewer [selects Glow and Wayland] and locks [eframe, egui and egui-winit
0.38.1][egui lock] with [winit 0.30.13]. Use
`ctx.send_viewport_cmd(ViewportCommand::WindowLevel(level))` with
`AlwaysOnTop` or `Normal`. It targets the [current viewport], which
[eframe routes] to [egui-winit]. This works without a Frame handle in
[deferred Finder windows]. Avoid changing their shared builder or targeting
the key window. Drop the choice when closing a viewer, including when
the root survives as a hidden host. The [setter is a hint] and [ViewportInfo]
has no level readback. A queued command alone proves nothing about stacking.

### macOS

[winit sets the level] of a [key-capable NSWindow] to floating or normal
without requesting focus. [AppKit levels] put floating windows above
ordinary windows. [NSWindow stays visible by default] on app deactivation.
Expect typing to remain in the other app until the viewer is activated.
Avoid focus requests and repeated raises. Ordering among floating windows,
visibility over another app’s fullscreen window and presence on every
Space are outside the promise. Test Mission Control too, since AppKit
defaults to [transient behavior] for non-normal levels.

**Fullscreen can leave a stale checkmark.** Both the [menu command] and
[keyboard shortcuts] use [borderless fullscreen]. On entry and exit,
[winit records the target and resets the level] before AppKit toggles.
[Restoration] covers style and maximization only. Clear the choice before
requesting fullscreen and on observing [native entry]. Disable the control
in fullscreen. Avoid automatic reapplication on the first reported
windowed frame, which can precede [transition completion]. Verify the
actual level after rapid toggles, cancellation and native exit before shipping.

### Wayland and Hyprland

Omit the control on Wayland. [winit’s setter is empty] and the pinned
[xdg_toplevel] has no general keep-above request. Parenting only orders a
surface above ancestors. Leave this to the compositor and keep PureViewer’s
[Hyprland layout observer] read-only.

On Hyprland **0.57.2**, focus the intended viewer, exit fullscreen and use
the compositor’s [window bindings] to float it if tiled. This puts it
[above tiles]. For visibility above ordinary floating windows too, toggle
`pin` on that [eligible window]. Hyprland [draws pinned windows later]
and [shows them across workspaces]. Unpin first, then retile if desired.
[Fullscreen while pinned] depends on `binds:allow_pin_fullscreen`.
[Changing z-order] only raises once. Avoid [forcing focus].

#### Could PureViewer ask Hyprland directly?

Yes, for a separate **Pin across workspaces** action. I found no built-in
[rule] or [window dispatcher] in 0.57.2 that keeps a viewer above ordinary
floating windows on just one workspace. Pinning or unpinning [assigns the
window to the monitor’s current workspace]. Leave layout changes to the
user and offer this only for an already floating, windowed viewer.

On [socket 1], [dispatch] wraps a [Lua dispatcher] in `hl.dispatch`.
This release [uses Lua] and rejects unsupported providers. Avoid legacy
Hyprlang `dispatch pin …` syntax. An illustrative request, never sent here,
uses an explicit [selector] and [action] (`disable` to undo).

```text
/dispatch hl.dsp.window.pin({window="stableid:18000001",action="enable"})
```

- Extend [PureViewer’s unique mapped native PID match] with [client fields]
  from `j/clients`. Prefer the [per-instance stable ID] over the pointer
  [address selector] (`address:0x…`). Format only validated hexadecimal
  digits into the Lua expression. Never omit the target, which [defaults to
  the focused window].
- A [missing target] can [return success]. Confirm the same viewer’s
  `pinned` field with a fresh snapshot after each request. Use the
  [socket 2] [pin event] (`pin>>hexaddress,0|1`) to trigger another read.
  Refresh on fullscreen and layout changes too, since [fullscreen while
  pinned] can temporarily clear the flag. Keep the action unavailable on
  unknown versions, ambiguous identity, stale state or IPC failure.
- Before implementation, test switching focus or workspaces mid-request,
  external unpinning, close and reopen, compositor disconnects and
  fullscreen restoration. A snapshot and a dispatch are separate requests.
  Rechecking afterward cannot undo a window moved to the wrong workspace.

## Pending verification

1. Overlap an image viewer, a gallery and a text editor. Use a Finder
   child on macOS and separate launches on Wayland. Compare both viewers
   at baseline, then change one at a time. Switch apps and type. Record
   which window stays visible and which receives input.
2. Click without moving, deliberately move, pan a zoomed image and open
   each menu. Compare with the option off. Track any focus-click jump
   separately in [#145](https://github.com/4ndrs/pureviewer/issues/145).
3. Switch desktops, enter and exit fullscreen, then disable or unpin.
   Confirm ordinary overlap returns. Close the root first and reopen a
   viewer. Record OS, compositor version, build SHA and results separately
   for macOS, plain Wayland and Hyprland. On Wayland verify the menu item
   is absent and distinguish manual compositor behavior from app behavior.

[menu modes]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/src/menu.rs#L221-L245
[selects Glow and Wayland]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/Cargo.toml#L8-L28
[egui lock]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/Cargo.lock#L446-L524
[winit 0.30.13]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/Cargo.lock#L3257-L3259
[current viewport]: https://github.com/emilk/egui/blob/4c9460b644b27168d16fdadf646f4390aab2250f/crates/egui/src/context.rs#L4582-L4587
[eframe routes]: https://github.com/emilk/egui/blob/4c9460b644b27168d16fdadf646f4390aab2250f/crates/eframe/src/native/glow_integration.rs#L1580-L1605
[egui-winit]: https://github.com/emilk/egui/blob/4c9460b644b27168d16fdadf646f4390aab2250f/crates/egui-winit/src/lib.rs#L2106-L2110
[deferred Finder windows]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/src/macos.rs#L106-L160
[setter is a hint]: https://github.com/rust-windowing/winit/blob/e9809ef54b18499bb4f2cac945719ecc2a61061b/src/window.rs#L1179-L1191
[ViewportInfo]: https://github.com/emilk/egui/blob/4c9460b644b27168d16fdadf646f4390aab2250f/crates/egui/src/data/input/viewport_info.rs#L28-L92
[winit sets the level]: https://github.com/rust-windowing/winit/blob/e9809ef54b18499bb4f2cac945719ecc2a61061b/src/platform_impl/macos/window_delegate.rs#L1531-L1538
[key-capable NSWindow]: https://github.com/rust-windowing/winit/blob/e9809ef54b18499bb4f2cac945719ecc2a61061b/src/platform_impl/macos/window.rs#L94-L120
[AppKit levels]: https://developer.apple.com/documentation/appkit/nswindow/level-swift.struct
[NSWindow stays visible by default]: https://developer.apple.com/documentation/appkit/nswindow/hidesondeactivate
[transient behavior]: https://developer.apple.com/documentation/appkit/nswindow/collectionbehavior-swift.struct/transient
[menu command]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/src/main.rs#L590-L594
[keyboard shortcuts]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/src/window.rs#L246-L263
[borderless fullscreen]: https://github.com/emilk/egui/blob/4c9460b644b27168d16fdadf646f4390aab2250f/crates/egui-winit/src/lib.rs#L2083-L2085
[winit records the target and resets the level]: https://github.com/rust-windowing/winit/blob/e9809ef54b18499bb4f2cac945719ecc2a61061b/src/platform_impl/macos/window_delegate.rs#L1411-L1448
[Restoration]: https://github.com/rust-windowing/winit/blob/e9809ef54b18499bb4f2cac945719ecc2a61061b/src/platform_impl/macos/window_delegate.rs#L1226-L1234
[native entry]: https://github.com/rust-windowing/winit/blob/e9809ef54b18499bb4f2cac945719ecc2a61061b/src/platform_impl/macos/window_delegate.rs#L235-L254
[transition completion]: https://github.com/rust-windowing/winit/blob/e9809ef54b18499bb4f2cac945719ecc2a61061b/src/platform_impl/macos/window_delegate.rs#L290-L311
[winit’s setter is empty]: https://github.com/rust-windowing/winit/blob/e9809ef54b18499bb4f2cac945719ecc2a61061b/src/platform_impl/linux/wayland/window/mod.rs#L429-L430
[xdg_toplevel]: https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/ee78491a237eaff9389a0ccf8680521d074407d3/stable/xdg-shell/xdg-shell.xml#L622-1230
[Hyprland layout observer]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/src/hyprland.rs#L83-L120
[window bindings]: https://github.com/hyprwm/hyprland-wiki/blob/b557374bff4633fb168f961483529440020d1de3/content/configuring/core/dispatchers.md#L92-L116
[above tiles]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/render/Renderer.cpp#L530-L567
[eligible window]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/config/shared/actions/ConfigActions.cpp#L287-L304
[draws pinned windows later]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/render/Renderer.cpp#L1274-L1327
[shows them across workspaces]: https://github.com/hyprwm/hyprland-wiki/blob/b557374bff4633fb168f961483529440020d1de3/content/configuring/core/rules/window-rules.md#L80
[Fullscreen while pinned]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/managers/fullscreen/FullscreenController.cpp#L384-L421
[Changing z-order]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/config/shared/actions/ConfigActions.cpp#L766-L780
[forcing focus]: https://github.com/hyprwm/hyprland-wiki/blob/b557374bff4633fb168f961483529440020d1de3/content/configuring/core/rules/window-rules.md#L179
[rule]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/desktop/rule/windowRule/WindowRuleEffectContainer.cpp#L12-L75
[window dispatcher]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/config/lua/bindings/LuaBindingsDispatchers.cpp#L1339-L1370
[assigns the window to the monitor’s current workspace]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/config/shared/actions/ConfigActions.cpp#L306-L327
[socket 1]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/ipc/s1/S1.cpp#L46-L82
[dispatch]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/ipc/s1/Commands.cpp#L1332-L1349
[Lua dispatcher]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/config/lua/bindings/LuaBindingsDispatchers.cpp#L999-L1006
[uses Lua]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/config/ConfigManager.cpp#L27-L35
[selector]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/desktop/state/ViewQuery.cpp#L148-L163
[action]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/config/lua/bindings/LuaBindingsInternal.cpp#L317-L343
[PureViewer’s unique mapped native PID match]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/src/hyprland.rs#L203-L236
[client fields]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/ipc/s1/Commands.cpp#L455-L520
[per-instance stable ID]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/desktop/view/window/WindowMetadata.cpp#L5-L9
[address selector]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/desktop/state/ViewQuery.cpp#L203-L214
[defaults to the focused window]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/config/shared/actions/ConfigActions.cpp#L57-L59
[missing target]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/desktop/state/ViewQuery.cpp#L203-L228
[return success]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/config/shared/actions/ConfigActions.cpp#L287-L304
[socket 2]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/ipc/s2/S2.cpp#L17-L28
[pin event]: https://github.com/hyprwm/Hyprland/blob/11cbc6c577b84ffb1edf4df3fc5b6128c3ae6947/src/config/shared/actions/ConfigActions.cpp#L329-L336
