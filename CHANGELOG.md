# Changelog

See the [installation guide](docs/install.md) for setup and build instructions.

## Unreleased

- Tab Manager now finds open tabs by path, even after renaming. Inspect
  opened folders, selected files and subfolders discovered recursively
  without switching tabs.

- **Settings → Gallery → Animated thumbnails** now covers GIF, animated
  WebP and APNG. Your saved GIF settings apply immediately to all three,
  including **All** and any choice to turn off file limits. Mixed galleries
  may show more motion and use more CPU, memory and network bandwidth.
  **Still** remains the default.
- Turn off **Limit large animations** to preview larger or longer files
  when the image memory budget allows. **Visible** now prepares up to four
  previews at once. Choose 1 to 16 workers under **Parallel decoding**
  without changing how many previews can play.

- Video thumbnails in the gallery now show a filmstrip. Animated images
  keep the play triangle.

- Fixed a Wayland issue that could stop further gallery thumbnail drags
  after an interrupted mouse press.

## [0.29.0]

- Go back and forward through the folders and grids you visited in each
  gallery tab. Use Command on macOS or Alt on Linux with Left for Back,
  Right for Forward and Up for the parent folder. Back and Forward
  restore your search, highlighted item and scroll position.
- Press Escape to collapse an active gallery search and keep the results
  visible. Click the filter pill to edit the search, or press Escape
  again to clear it.
- Press **D** to switch between the flat grid and folder view. You can
  change this shortcut and the navigation keys in **Settings → Shortcuts**.

## [0.28.0]

- Browse folders within a collection tab. Click the folder button at
  the bottom right to group files already in the tab without rescanning the
  disk. Folders appear first, with previews and file counts. Switch back
  to the grid to pick up where you left off.
- In folder view, search finds folder names as well as filenames, even
  with **Path** off. Open a matching folder to browse its contents.
  The flat grid still searches filenames by default.
- Restoring a window now loads only the active tab at first. Other tabs
  show **Unloaded** until you select them. To load all tabs at once,
  turn off **Settings → Loading → Load restored tabs on selection**.
  Opening a saved gallery still loads all its tabs.
- Gallery search keeps text you type immediately after opening it,
  including when you use a custom shortcut or **Edit → Find in Gallery…**
  on macOS.

## [0.27.0]

- Image view now keeps the gallery’s rounded frame. The drag handle and
  close button fade with the pointer after two seconds of inactivity.
  Move the pointer to bring them back.
- On macOS, image windows now cast a shadow by default. Turn it off in
  **Settings → Window → Show shadow in image view**. Fullscreen and the
  **Transparent** background hide both the frame and the shadow.
- PureViewer has a new app icon, Paper Swift.
- Fixed a Wayland issue where opening About or another dialog could
  switch the viewer to dark mode on a light desktop when appearance
  was set to **Auto**.
- The official macOS disk images for Apple silicon and Intel are now
  signed with Developer ID and notarized by Apple.

## [0.26.1]

- Use the eyedropper in **Custom Color** to pick a screen color for the
  background or a tab. Choose **Pick**, sample a color, then **Apply**.
  For a tab, choose **Save** in Edit Tab to keep the change. On Linux,
  screen sampling requires a desktop portal with color picker support.
- Fixed a macOS issue that could stop tabs from expanding on hover after
  opening Settings from the context menu and returning to the viewer.

## [0.26.0]

- Open **Tab Manager** with Command+Shift+K on macOS or Ctrl+Shift+K
  on Linux. Search, switch and reorder open tabs, or manage saved
  galleries in the same window. Use a tab’s **…** menu to edit or close
  just that tab. **Edit Tab** now supports custom colors.
- Settings, About, Open Folder, Add Folders and Custom Color now open
  in separate windows. Click the viewer to bring a hidden dialog back.
  Wayland users can target individual dialogs with window rules.
- Right-click menus use the system menu on macOS. On Wayland, a popup
  can extend beyond the viewer. Look under **Options → Appearance**
  to switch themes from the gallery, an image or an empty window.
- Window controls and scrollbars now follow the selected appearance.
- In builds with video support, turn on **Settings → Experimental →
  Video playback** to customize video keys under **Shortcuts → Video**.
  Turning playback off hides the shortcuts and keeps your assignments.
- Fixed a macOS issue that could leave folder options stuck on screen
  after you chose a folder or canceled the picker.

## [0.25.1]

- Folder browsing skips files whose names start with `._`, even when
  **Include hidden files and folders** is on. Open genuine images with
  this prefix directly to view them.
- In builds with video support, use **Settings → Experimental → Choose
  libmpv…** to select a trusted libmpv 2 shared library. Enable **Video
  playback** separately, then choose **Save** and restart PureViewer. To
  restore the default search, select **Use automatic lookup**, save and
  restart. For terminal launches, `PUREVIEWER_LIBMPV` takes precedence over
  the Settings selection.

## [0.25.0]

- Set **Max depth** directly in **Open Folder…** and **Add Folders…**.
  Depth 1 includes only the selected folder. Type a depth, use − and +,
  or select **All subfolders**. The same dialog lets you include hidden
  files and folders.
- Toggle switches in Settings, the folder options and Saved Galleries
  by clicking their labels or pressing Space when the switch has focus.
- When a gallery includes the same folder more than once, Live Updates
  handles large batches of removals and replacements more efficiently.
- On macOS, the drag preview matches the gallery thumbnail’s size and
  square crop and keeps the point you grabbed under the pointer.
- On macOS, turn on **Settings → Experimental → Skip automatic folder
  rescans** if a network folder requests a full rescan on every save.
  Live Updates still handles named file changes. Use **Refresh (F5)**
  to pick up changes that macOS reports only at the folder level.
- Experimental video playback shows elapsed and total time when space
  allows and the duration is known. The elapsed time shows your seek
  target while you drag the timeline. Press comma or period to pause
  and step back or forward one frame. Hold either key to keep stepping.
- Video playback defaults to a 1,280 px resolution limit. Turn off
  **Limit video resolution to 1,280 px** in **Settings → Experimental**,
  save and relaunch to request the original display size. Renderer
  limits still apply and larger frames can slow playback.

## [0.24.0]

- In **Settings → Gallery → GIF thumbnails**, keep **Still** (the default)
  or animate GIFs on hover, when selected or while visible. **Visible**
  previews up to four GIFs at once by default. Adjust **Preview limit**
  to change how many play together.
- Browse WebM, MP4, MKV and MOV clips alongside images. Open a clip to
  play it on a loop. New tabs start muted. Move the pointer to show
  controls for pausing, seeking and adjusting the volume.
  Use **Tracks** to choose embedded audio and subtitles when available.
  Right-click and choose **Open Externally** to play the clip in your
  system’s default app.
- Video playback is experimental and off by default. Install mpv with
  libmpv 2 separately. Standard macOS builds include the loader. On
  Linux, build with `--features video`. Turn on **Settings → Experimental
  → Video playback**, save, quit PureViewer and reopen it.

## [0.23.1]

- The expanded tab list now uses the gallery’s compact layout in every view.
  It stays steady when you switch between the gallery and image view while
  the list is opening. **Tab dots** still controls where the dots are visible.

## [0.23.0]

- In **Settings → Shortcuts**, search by action, key or view. To add N
  for **Next Image**, select **+** beside the action, press N and choose
  **Add**. Right and Enter still advance. You can also replace or remove
  shortcuts. PureViewer checks for conflicts in each view and protects
  reserved keys. Choose **Save** to apply your changes across launches.
- Settings now has a category sidebar, a category list in narrow windows,
  and aligned controls. Edits stay in place as you switch categories.
- **Edit tab**, **Saved galleries** and **About PureViewer** share the
  updated dialog styling. Empty tabs and the **Open Folder** and
  **Add Folders…** panels use the same button styles. The folder panel
  keeps the same width when you open **Custom depth…**.
- Drag the **Custom Color** title to move the panel. Clicking outside or
  switching windows keeps your draft open. Choose **Cancel** or press
  Escape to discard it.

## [0.22.0]

- **Open Folder…** now lets you choose how deep to search and whether
  to include hidden files and folders. To skip these options, press
  Command+Shift+O on macOS or Ctrl+Shift+O on Linux. The shortcut opens
  the picker with **This folder only** and excludes hidden items.
- Empty tabs now share the gallery’s rounded frame, drag handle and close
  button. The opening buttons have matching heights and clearer keyboard
  focus. To hide the frame and controls, turn off **Style gallery and
  empty windows** in **Settings → Window**.
- **Custom depth…** is easier to use by keyboard and in narrow windows.
  Type the maximum depth or adjust it with − and +. The value is kept
  when you switch between **Max depth** and **All subfolders**.
- Right-click an empty tab, the gallery or an image and choose **Auto**,
  **Dark** or **Light** under **Options → Appearance**. The choice
  applies immediately and is saved to the same preference as Settings.

## [0.21.0]

- Choose **Open → Add Files…** or **Open → Add Folders…** to add images
  to the current file or folder tab. On macOS, both commands are also in
  the **File** menu. PureViewer keeps your selection, search and sort
  order and skips image paths already in the tab.

## [0.20.0]

- Choose **Folder, then Name** or use `--sort folder` to group images by
  parent folder. Folder and file names sort naturally, so Album 2 comes
  before Album 10 and page2.jpg comes before page10.jpg.
- Choose **Saved galleries → … → Update from this window…** to review
  the tab counts and any skipped tabs. Confirm to replace the saved tabs
  with all reusable tabs in this window and keep the gallery’s name.

## [0.19.0]

- The gallery window now has rounded corners and a thin white outline.
  Drag the grip at the top to move a floating window or click × to close it.
  Turn off **Settings → Window → Style gallery window** to bring back
  the inset around thumbnails and hide the frame and controls.
- In image view, the pointer hides after two seconds of inactivity over
  the canvas, even in fullscreen. Move it, click or scroll to bring it
  back. The first click or scroll still works.

## [0.18.0]

- Right-click in image view, the gallery or an empty window to open a
  classic menu with a consistent layout. **About PureViewer** is also
  available from a gallery thumbnail or gap.
- On macOS, use the native menu bar to open files and folders, find images
  in the gallery, and switch views. Commands apply to the focused
  PureViewer window and its active tab.

## [0.17.0]

- Drag a tab dot or row up or down to reorder tabs in the current window.
  Press Escape to cancel the drag.
- Uncheck **Options → Live Updates** to pause automatic folder updates
  for one tab, even before opening a folder. Saved galleries and restored
  tabs keep this choice. **Refresh** and **Hard Refresh** still work while
  paused. Check **Live Updates** again to catch up and resume watching.

## [0.16.0]

- Check **Include hidden files and folders** in **Open Folder Options…**
  or pass `--include-hidden` with paths on the command line to discover
  dot-prefixed images and subfolders within the chosen depth.
- Turn on **Settings → Folders → Remember picker locations** to suggest
  separate starting folders for **Open File** and **Open Folder** across
  launches. This setting is off by default.
- While a native file or folder picker is open, its window pauses tab
  switching, opening and closing so the selection goes to the original tab.
- On macOS, use **Command+V** to paste a path into **Go to Folder** in
  either picker. The **Edit** menu also supports Cut, Copy and Select All
  in the focused native text field.

## [0.15.0]

- Choose **Save all tabs…** to save a named gallery or tab group with
  its original inputs, searches, sort orders and optional current images.
  Reopen it from **Saved galleries…** or use Quick search with
  **Command+K** on macOS or **Ctrl+K** on Linux. Folders reopen with
  their current contents.
- Turn on **Settings → Window → Restore previous tabs** to reopen the
  previous multi-tab collection when launching without paths. This is
  off by default.
- Opening a thumbnail while a collection is loading keeps the discovery
  or sorting count visible in image view, even with **Show File Info**
  off.
- In development builds with Git metadata, click the short commit hash in
  **About PureViewer** to open the commit on GitHub. Run `pview --version`
  to print the version in the terminal.

## [0.14.0]

- Open the gallery search filters with the sliders button. The panel
  stays open while you adjust **Path**, **Match Case** and file types.
  Press Escape to dismiss the panel and keep your search.
- Choose **Auto**, **Dark** or **Light** under **Settings → Appearance**.
  **Auto** follows the system appearance on macOS and uses the desktop
  portal on Wayland, with Dark as the fallback.
- Launch with `--background` to set the image background for that window.
  **Background (This Window)** lets you change it for all tabs in that
  window without saving it as the default.
- **Fit window to image** now requests an opening size of at least
  480 × 280 logical points when the display allows, so tiny images open
  in a usable window.
- On Wayland, a file drag preview matches the size and square crop of the
  pressed gallery tile and keeps the grabbed point under the pointer.
- On macOS, the window starts moving only after the pointer moves far
  enough to distinguish a drag from a click.
- On macOS, the `f` fullscreen shortcut starts the transition when you
  release the key.

## [0.13.0]

- In image view, **File Info** now shows your position in the collection
  or search results and the file’s last modification time when available.
- Follow refresh and sort progress in both the gallery and image view.
  Press `i` to hide or show progress with **File Info** while work continues.
- Switching tabs preserves date sorting progress. Sorts can finish in
  the background while the active tab gets priority. When you return,
  the gallery can reuse recently viewed thumbnails.

## [0.12.0]

- Select multiple files with **Open File** to browse just those images
  in the active tab. With **Open Folder**, select multiple folders to
  see their images in one gallery. If you include subfolders, the same
  depth applies to each selected folder.
- Zooming out on still images now reduces jagged edges and flicker in
  fine patterns. The 1:1 view stays unchanged. If memory or graphics
  support is limited, PureViewer falls back to linear filtering.

## [0.11.1]

- On Wayland, opening PureViewer without a file now uses your saved
  gallery size. Resizing an empty window leaves that preference unchanged.
- If Refresh can’t read a folder or some of its contents, updates in other
  folders no longer clear the warning. A successful refresh of the affected
  folder clears it.

## [0.11.0]

- Open a new collection tab with **Command+T** on macOS or **Ctrl+T** on
  Linux. Switch with **Ctrl+Tab**. Each tab keeps its search, scroll
  position and zoom until you close it.
- Move to the left edge or press **F6** to see your tabs. Rename them,
  choose colors and use Filmstrips to recognize collections by up to
  three thumbnails you’ve already browsed.
- Colored tab dots stay visible in the gallery and empty tabs by default.
  Choose **Always** or **Auto-hide** under **Window → Tab dots** to
  change when they appear.
- PureViewer keeps watching folders in inactive tabs and checks changed
  files when you return.
- Choose how far to look before opening a folder recursively. Include
  one or two levels of subfolders, set a custom depth or include them all.
- PureViewer now uses system fonts across windows to display multilingual
  labels and filenames.

## [0.10.0]

- Choose **Open → Open Folder Recursively…** from the right-click menu
  to include images in subfolders. This applies only to the folder you open.
- Use `pview --max-depth 2 FOLDER` to include images in the folder and
  its immediate subfolders. Each step counts, including the filename.
- Recursive collections now update automatically within the chosen depth.
  If PureViewer can’t watch a folder tree, you can still browse it as a
  **Snapshot**. Other watched folders keep updating.
- Press **F5** or choose **Refresh** in either view to check for missed
  changes at the original depth and retry automatic updates. If a replaced
  image still looks stale, use **Hard Refresh** with **Command+Shift+R**
  on macOS or **Ctrl+F5** on Linux.
- Improved contrast makes gallery search easier to read on its dark overlay.

## [0.9.0]

- Replace the current collection from **Open → Open File** or **Open Folder**
  in the right-click menu. Press **Command+O** on macOS or **Ctrl+O** on
  Linux to open a file. Add **Shift** to open a folder in the gallery.
- While typing in gallery search, click a thumbnail to highlight it and
  focus the grid. Click again or press **Enter** to open it. Your search
  and scroll position stay in place when focus moves to the grid.
- When loading takes longer, a brief wave of dots appears on thumbnails
  being decoded and in image view while waiting for a preview. With
  **Reduce Motion** on macOS, image view shows **Loading…** instead.
- Changing the sort keeps the visible gallery row in place when possible.
  For date sorts, the counter shows how many timestamps PureViewer has checked.
- New image windows open at **Gallery size** by default. Choose **Fit window
  to image** under **Settings → Window → Open images at** to size the window
  to the first image. If the dimensions are unavailable within 150 ms, the
  window opens at gallery size and keeps that size when the image appears.

## [0.8.0]

- Open **Settings…** from the right-click menu or press **Command+,** on
  macOS or **Ctrl+,** on Linux. Adjust image preloading, memory use,
  thumbnail size and the default folder sort order.
- Choose 4, 8 or 16 points between thumbnails in **Settings → Gallery**.
  Changing the spacing keeps the same columns and your place in the grid.
- Press **Shift+T** or use **Options** in the right-click menu to toggle
  pinning for the current window. On macOS, **Always on Top** keeps it
  above ordinary windows in the same Space until you enter fullscreen.
  On Hyprland 0.57.2, **Pin Across Workspaces** keeps a floating window
  visible across workspaces on its monitor. Other Wayland compositors
  don’t offer this control in PureViewer.
- Fixed missing submenu arrows and macOS Command symbols (⌘) in the
  right-click menu’s shortcut hints.

## [0.7.0]

- Search the current gallery with `/`, **Command+F** on macOS or **Ctrl+F**
  on Linux. Type part of a filename to see matches as you type. Use
  **Path** to include folder names, **Match Case** to match capitalization
  or **Type** to filter by file extension, even with no search text.
- Press **Down** to focus the grid and **Enter** to open the highlighted
  match. Use **Left** and **Right** to browse matches. Returning to the
  gallery keeps your search. With menus closed, press **Escape** in the
  gallery to clear all filters and close search.
- Choose **Open Folder** in an empty window to browse a folder in the
  same window using your saved sort order. Press **Command+Shift+O** on
  macOS or **Ctrl+Shift+O** on Linux.

## [0.6.0]

- If a replaced image still looks stale after Refresh, try **Hard Refresh**
  with **Ctrl+F5** on Linux or **Command+Shift+R** on macOS. It reloads
  the current image even when file metadata is unchanged, rebuilds
  thumbnails as they come into view and tries to reconnect folder
  notifications. Like Refresh, it requires an explicitly opened folder
  in non-recursive mode. A network share may still return stale data.
- The gallery fits whole columns across the window as you resize it
  without changing your preferred thumbnail size.
- A click that focuses the gallery usually leaves the selection in place.
  Click again to open the thumbnail. If moving the pointer already
  focused the gallery, one click still opens it.
- **Path copied** briefly confirms when you copy a path from **File Info**,
  even if the image failed to open.
- The right-click menu now shows separators only between visible groups.

## [0.5.0]

- Keep galleries up to date as images are added, edited, renamed or
  removed directly inside an explicitly opened folder.
  This works with one folder or several in a selection, including
  folders that start empty. Recursive browsing uses a snapshot.
- Press **F5** or choose **Refresh** from the right-click menu in the
  gallery or image view to check those folders for missed changes.
  Network shares can miss notifications, especially for changes made
  from another computer.
- New gallery windows use most of the available screen space by default.
  Resize a floating gallery to save its width and height for future
  windows and launches. Smaller screens can limit the opening size
  while preserving your preference.
- The gallery groups large numbers for readability, as in
  **1,234 of 10,000**. **Sorting…** and **Shuffling…** now appear in
  the top left, where loading progress appears, even after discovery.
- On Wayland, dragging a loaded gallery thumbnail shows a preview of
  that thumbnail at the pointer.

## [0.4.0]

- Browse galleries in **Name**, **Newest first**, or **Oldest first**
  order as images arrive. The gallery follows the top until you scroll,
  navigate or open an image. It then keeps your place as new images
  appear. Press Home to follow the top again.
- The gallery shows **Waiting for folder…** if a single folder is slow
  to return its first image. If sorting is still catching up after
  discovery, **Sorting… 56 / 80** shows how many images are in the
  grid out of the total found.
- **Shuffle** and sorted launches directly into image view still wait
  for the full collection, including the end of piped input.

## [0.3.0]

- Each collection starts in **Fit to Window**. The image grows or
  shrinks as you resize the window. Press `1` for **Actual Size** or
  `0` to fit again. PureViewer remembers that choice as you browse
  the collection. Manual zoom applies only to the current view.
- Drag a gallery thumbnail into an app that accepts files to share
  one original file at a time, including animations. The gallery
  selection stays in place.
- Right-click a still image or its thumbnail and choose **Copy Image**
  to copy a full-resolution PNG with transparency. Image view includes
  your rotations. The full image must fit in memory. On Wayland, keep
  PureViewer open until you paste.

## [0.2.0]

- Press Escape in windowed image view to open the gallery. In fullscreen,
  the first press leaves fullscreen.
- In the gallery, use Home and End to jump to the first and last cells,
  or Page Up and Page Down to move a screenful at a time.
- Drag the gallery scrollbar or click its track to browse rows without
  changing the current image.
- Once loading finishes, **Show File Info** displays the highlighted
  cell’s position in the gallery, such as **18 of 120**. Press `i` to
  toggle the same setting in the gallery and image view.
- On Hyprland, hold Alt while dragging to move a window detected as
  tiled. You can still drag a zoomed image to pan it.
- On Wayland, a window resized on an inactive workspace can keep
  responding to the compositor while it waits for the next frame.
- Building from source now requires Rust 1.95 or newer.

## [0.1.0]

PureViewer opens local images on macOS and Linux with native Wayland.

- Browse folders in a thumbnail gallery, include subfolders with `-r`, or
  pipe a list of paths to `pview -`. Sort by name or modification time,
  or shuffle the collection.
- Zoom in around the pointer, pan, rotate and switch between fit, actual
  size and fullscreen.
- Play GIF, WebP and APNG animations. Pause playback to inspect individual
  frames.

### Installation

- **macOS** — Choose the `arm64` disk image for Apple Silicon or `x86_64`
  for Intel. The app is ad-hoc signed and lacks Developer ID signing and
  notarization. macOS may block downloaded builds.
- **Linux** — Build from source for Wayland. HEIC photos require libheif
  with an HEVC decoder.
