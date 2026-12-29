# Screen eyedropper feasibility

[#478](https://github.com/4ndrs/pureviewer/issues/478) has a system-picker candidate
on macOS and a backend-dependent candidate on Wayland. The findings below come
from API documentation and source inspection. Desktop verification is pending.

## macOS

- AppKit's `NSColorSampler` is available on macOS 10.15 and later. It shows a system
  magnifier and asynchronously returns one `NSColor` on the main thread. The
  callback receives `nil` on cancellation. Invoke it from the UI thread and
  convert the sample with `usingColorSpace(.sRGB)` before reading its components.
  Treat an unsuccessful conversion as no sample. [AppKit introduction](https://developer.apple.com/videos/play/wwdc2019/210/) · [Selection API](https://developer.apple.com/documentation/appkit/nscolorsampler/show(selectionhandler:)) · [Color conversion](https://developer.apple.com/documentation/appkit/nscolor/usingcolorspace(_:))
- The picker returns a color without giving PureViewer a screenshot. Apple's
  sampler documentation does not specify Screen Recording prompt behavior.
  Verify cross-app sampling with a freshly launched packaged app and record
  whether permissions are requested and what happens if denied.

## Wayland

- Call `org.freedesktop.portal.Screenshot.PickColor` on the session bus. The
  portal returns a request handle and reports the result asynchronously as
  three normalized sRGB components. Subscribe before issuing the request using
  a unique handle token. Handle response codes 1 (cancelled) and 2 (other
  failure), missing or invalid values, and D-Bus errors without changing the
  draft. A backend can report cancellation as a generic failure.
  [Screenshot API](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Screenshot.html#org-freedesktop-portal-screenshot-pickcolor) · [Request API](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Request.html)
- Hyprland's backend v1.5.0 registers Screenshot interface version 2 only when
  `grim` is on its service PATH. It prefers `hyprpicker` in RGB mode without
  autocopy. With only `slurp` available for selection, it uses `slurp -p` and
  reads a one-pixel PPM from `grim` through stdout. This fallback does not force
  capture scale 1 and rejects non-1×1 output. Its parser also normalizes
  whitespace over binary PPM data, so test channels such as decimal 10 and 32.
  [Backend registration](https://github.com/hyprwm/xdg-desktop-portal-hyprland/blob/v1.5.0/src/core/PortalManager.cpp#L345-L357) · [Picker code](https://github.com/hyprwm/xdg-desktop-portal-hyprland/blob/v1.5.0/src/portals/Screenshot.cpp)
- `xdg-desktop-portal-wlr` v0.9.0 implements PickColor via `slurp -p` and
  `grim -s 1`, reading a 1×1 PPM through stdout. It reports selection errors
  through D-Bus. The current portal frontend delegates PickColor directly to the
  backend, so the Screenshot permission flow is not evidence of a separate
  permission prompt for PickColor. Check the actual session's selected backend
  and helper availability. A missing portal, absent picker or unsuitable session
  should leave manual entry available. [wlroots backend](https://github.com/emersion/xdg-desktop-portal-wlr/blob/v0.9.0/src/screenshot/screenshot.c#L152-L300) · [Portal frontend](https://github.com/flatpak/xdg-desktop-portal/blob/main/desktop-portal/screenshot.c#L460-L550) · [Backend selection](https://flatpak.github.io/xdg-desktop-portal/docs/portals.conf.html)

## Expected behavior and validation

- Convert finite sRGB components to 8-bit RGB by multiplying by 255 and
  rounding. Clamp converted AppKit components to the representable range and
  reject out-of-range portal tuples. Use the existing hex value for the draft.
  Picking previews the draft, Apply commits it and Cancel restores the prior
  background. Ignore late replies after the draft closes. Leave the clipboard
  alone unless the user selects a separate Copy action.
- On both platforms sample opaque synthetic patches from a separate app. Compare
  the hex values for black, white, primaries and mixed values. Test each screen,
  monitor boundaries, mixed display scales and fractional Wayland scaling.
  Record configured profiles and treat wide-gamut and HDR separately from
  baseline sRGB. Helpers normalize captured RGB bytes without an explicit
  profile conversion in the inspected portal paths.
- Verify Escape, denial where a prompt exists, missing helpers or service,
  closing the draft during a pick and retrying. Record OS, backend and version,
  helper path, scaling and expected versus observed hex. Confirm manual entry
  still works and that PureViewer creates no capture file.
- Track AppKit integration and Wayland portal integration as separate follow-up
  changes after verifying their supported desktop paths.
