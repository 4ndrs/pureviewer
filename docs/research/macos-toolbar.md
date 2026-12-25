# A native toolbar for the macOS gallery

For [#229](https://github.com/4ndrs/pureviewer/issues/229), **try a unified
AppKit toolbar in one local window**. Keep the image edge-to-edge as in
[#44](https://github.com/4ndrs/pureviewer/issues/44). No changes to defaults,
Wayland or release builds are proposed.

## Three options

| Option | Appearance | Trade-off |
| --- | --- | --- |
| [Current window][window] | Native corners, hidden title and buttons. | Gallery actions stay in menus and shortcuts. |
| Transparent title bar with standard buttons | The [full-size view][full] and [transparent title bar][clear] are already in place. Show traffic lights on the left at creation with one builder setting. | egui controls on the right would need custom layout, hit testing, accessibility and styling. Switching buttons per view still needs native code. |
| [Unified toolbar][unified] | Hide the title. Try [no separator][separator] and flexible space before Sort, More and Search on the right. | AppKit supplies native grouping. PureViewer must manage an `NSToolbar` and actions per window. |

[On Tahoe][glass], AppKit groups buttons on glass by control type. Search
can have its own capsule. Toolbar size can affect corner radius. The
[automatic scroll edge effect][edge] lives in `NSScrollView`, while
[PureViewer scrolls the grid itself][wheel]. Extend just the background
under the controls for a continuous surface.

## Window integration

With [eframe 0.38.1 and winit 0.30.13][lock], [egui-winit][mapping] maps
`with_titlebar_shown(false)` to transparency. [winit][buttons] hides the
standard buttons individually. Changing these builder flags [requests recreation][patch] and
[Glow drops the window and surface][glow].
eframe can [measure][metrics] and [position][position] traffic lights.
Neither helper installs a toolbar.

Use the root [Frame handle][handle] and [raw-window-handle 0.6.2][raw]
to reach `NSView.window` on the main thread. Follow the
[existing Objective-C bridge][build], preserve [winit’s window delegate][delegate]
and change [standard button][standard] visibility on that same window.
[Deferred Finder viewers][finder] receive no Frame. Before expanding beyond
the root, prove a stable viewport-to-window association, potentially via
an upstream creation hook. Never infer identity from focus, title or
position. Release callbacks when a viewer closes, including the hidden root.

## Compatibility

AppKit SDK 27.3 headers (`NSWindow.h`, `NSSearchToolbarItem.h` and
`NSMenuToolbarItem.h`) date unified style, separator control and
[collapsing search][search] to macOS 11 and [menu items][menu] to 10.15.
These APIs fit SDK 15.5. Keep the minimal window below 11.
[Rust’s default targets][targets] differ on Intel (10.12) and Apple silicon
(11.0). Check [both packaged architectures][ci] before inferring support.

Inspect each build with
`xcrun vtool -show-build PureViewer.app/Contents/MacOS/pureviewer`.
The sampled 0.7.0 binary reported `minos 11.0`, SDK 15.5. A local debug
build reported the same minimum and SDK 27.3. [Apple explains][sdk] that
Xcode 16 builds retain the older appearance on Tahoe while Xcode 26 adopts
the new controls. Compare release and newer SDK builds on the same Mac
before promising glass.

## Local experiment and pending validation

1. In the root window, open a synthetic folder. Show traffic lights and
   one trailing Search button only in the gallery. Focus the
   [existing search bar][filters] on click.
   Repeatedly switch with Enter and `g`. Compare window identity, outer
   frame, drawable bounds and saved gallery size before, during and after.
   Stop for any jump, flash, lost corners or residual image inset.
2. Measure [contentLayoutRect][rect] after layout, resize and fullscreen
   transitions. Convert window coordinates to egui points. Use one gallery
   rectangle for [grid painting, scrolling and hits][grid], including
   [copy targets][copy]. Keep the [loading count][count], [position][status]
   and search bar below the controls. Test narrow widths, first-row clicks,
   scrollbar grabs, wheel input, empty-space dragging, file drags and
   Command-drag. No toolbar action should reach the grid.
3. If stable, try Sort and More → Refresh using [existing commands][actions].
   Give Sort lower [overflow priority][priority] than Search. Check menu
   access and leave room to drag. If testing `NSSearchToolbarItem`, replace
   only the editor. Share one query and return focus to the grid.
   Verify Path, Match Case, Type, Command+F, `/`,
   Down, Enter, Escape, text composition and retained matches against the
   [current behavior][usage].
4. Before adoption, repeat in overlapping Finder windows, after closing the
   root, and through fullscreen entry and exit in either view. Check image
   pan, move and resize, VoiceOver labels and order, keyboard navigation,
   Increase Contrast and Reduce Transparency on older and newer macOS.

All native interaction and appearance checks remain open.

[window]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/src/main.rs#L161-L176
[full]: https://developer.apple.com/documentation/appkit/nswindow/stylemask-swift.struct/fullsizecontentview
[clear]: https://developer.apple.com/documentation/appkit/nswindow/titlebarappearstransparent
[unified]: https://developer.apple.com/documentation/appkit/nswindow/toolbarstyle-swift.enum/unified
[separator]: https://developer.apple.com/documentation/appkit/nstitlebarseparatorstyle/none
[glass]: https://developer.apple.com/videos/play/wwdc2025/310/?time=325
[edge]: https://developer.apple.com/videos/play/wwdc2025/310/?time=567
[wheel]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/src/gallery.rs#L690-L721
[lock]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/Cargo.lock
[mapping]: https://github.com/emilk/egui/blob/4c9460b644b27168d16fdadf646f4390aab2250f/crates/egui-winit/src/lib.rs#L2478-L2488
[buttons]: https://github.com/rust-windowing/winit/blob/e9809ef54b18499bb4f2cac945719ecc2a61061b/src/platform_impl/macos/window_delegate.rs#L535-L615
[patch]: https://github.com/emilk/egui/blob/4c9460b644b27168d16fdadf646f4390aab2250f/crates/egui/src/viewport.rs#L904-L931
[glow]: https://github.com/emilk/egui/blob/4c9460b644b27168d16fdadf646f4390aab2250f/crates/eframe/src/native/glow_integration.rs#L1672-L1698
[metrics]: https://github.com/emilk/egui/blob/4c9460b644b27168d16fdadf646f4390aab2250f/crates/eframe/src/native/macos.rs#L6-L57
[position]: https://github.com/emilk/egui/blob/4c9460b644b27168d16fdadf646f4390aab2250f/crates/eframe/src/epi.rs#L877-L918
[handle]: https://github.com/emilk/egui/blob/4c9460b644b27168d16fdadf646f4390aab2250f/crates/eframe/src/epi.rs#L791-L803
[raw]: https://github.com/rust-windowing/raw-window-handle/blob/5fda8e8420b069368e9450e70c2869e32dcdffc1/src/appkit.rs#L46-L90
[build]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/build.rs#L12-L29
[delegate]: https://github.com/rust-windowing/winit/blob/e9809ef54b18499bb4f2cac945719ecc2a61061b/src/platform_impl/macos/window_delegate.rs#L737-L749
[standard]: https://developer.apple.com/documentation/appkit/nswindow/standardwindowbutton(_:)
[finder]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/src/macos.rs#L99-L160
[search]: https://developer.apple.com/videos/play/wwdc2020/10104/?time=810
[menu]: https://developer.apple.com/documentation/appkit/nsmenutoolbaritem
[targets]: https://doc.rust-lang.org/rustc/platform-support/apple-darwin.html
[ci]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/.github/workflows/rust-ci.yml#L55-L82
[sdk]: https://developer.apple.com/videos/play/wwdc2025/102/?time=1098
[filters]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/src/gallery/search.rs#L222-L382
[rect]: https://developer.apple.com/documentation/appkit/nswindow/contentlayoutrect
[grid]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/src/gallery.rs#L855-L990
[copy]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/src/gallery.rs#L818-L839
[count]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/src/gallery.rs#L282-L322
[status]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/src/gallery.rs#L1005-L1030
[actions]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/src/main.rs#L607-L655
[priority]: https://developer.apple.com/documentation/appkit/nstoolbaritem/visibilitypriority-swift.property
[usage]: https://github.com/4ndrs/pureviewer/blob/9d497f5e676b27b8af780380ba4671dcfc33cfe5/docs/usage.md#L344-L371
