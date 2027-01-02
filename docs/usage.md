# Using PureViewer

## Dialog windows

Settings, About, Open Folder, Add Folders and Custom Color open in separate
windows. Drag the title area to move one. Resize Settings from its corner.
Closing a dialog without saving or applying discards its draft. The viewer
that opened the dialog waits until you finish. If a dialog is hidden behind
the viewer, click the viewer to bring it back. On Wayland the dialog may
return to the center of the screen.

## macOS menu bar

The macOS menu bar keeps the same menus in an empty window, in the gallery
and in image view. Commands apply to the focused PureViewer window and its
active tab. Commands that are unavailable in the current view are dimmed.
Right-click menus are also available.

- **PureViewer** opens About and Settings and provides the standard macOS
  services, hide and quit commands.
- **File** opens files, folders, recent images and saved galleries, creates and
  saves tabs, and refreshes folder collections. **Close Tab** (Command+W)
  closes the active tab. With one tab left, **Close Last Tab and Window**
  closes the window using the same shortcut.
  **Close Window** (`q`) closes the focused window with all its tabs.
  **Quit PureViewer** (Command+Q) closes all windows in the app.
- **Edit** provides native text editing in file and folder pickers.
  **Copy Image** copies the current still image or the highlighted still
  thumbnail when it has loaded. **Find in Gallery…** (Command+F) focuses
  gallery search.
- **View** switches between image and gallery view and controls File Info,
  zoom, rotation, background, animation playback, thumbnail size, sorting
  and fullscreen.
- **Go** navigates images and tabs and opens the tab list. **Window** lets
  you select a tab or window and toggle Always on Top.

Use **File → Recent Images** to reopen a recent image or change the history
setting.

## Open files and directories

Pass local paths to `pview` or `pureviewer`. Quote paths containing spaces.
Prefix a relative filename beginning with a dash with `./`, for example
`pview ./--help`. Run either command with `-h` or `--help` alone to print
usage and examples without opening a window. Run `pureviewer --version` or
`pview --version` alone to print the [About version](#about-pureviewer)
and exit. Help and version information go to standard output with exit
status 0. Both commands use `pureviewer` in their output. Invalid arguments
print an explanation, a corrected example and a help hint to standard error
and exit with status 1. For example, replace `pview --max-depth=2 .` with
`pview --max-depth 2 .`.

Right-click in the window and choose **Open** at the top of the context
menu. In an empty window, click **Open File** or **Open Folder**, or
press Tab until the button turns blue and press Enter.

- **Open File** (Command+O on macOS, Ctrl+O on Linux) opens one or more
  files in image view. Start at the first file and navigate through only
  the chosen files in the order the dialog returns them.
- Choose **Open → Open Folder…** in the gallery or image view, **File →
  Open Folder…** on macOS, or the **Open Folder** button in an empty tab.
  The dialog starts at **Max depth** 1 with hidden items excluded.
- Press Command+Shift+O on macOS or Ctrl+Shift+O on Linux to open the
  native folder picker directly at depth 1 with hidden items excluded.

![Open Folder with Max depth set to 1 and hidden files and folders excluded](../assets/Open-Folder.png)

Select one or more folders to open their images in a single gallery.
One folder uses the saved directory sort order. Multiple folders start
in Original order, grouped by folder in the order the picker returns them.

On macOS, press Command+Shift+G in either picker to open **Go to Folder**.
Use Command+V to paste a path. The **Edit** menu also offers Cut, Copy
and Select All for the focused native text field.

Each chosen folder is level 1. **Max depth** 1 opens only direct images.
Set the depth by typing a number or using − and +. Depth 2 includes
immediate subfolders and depth 3 includes their subfolders too.
Select **All subfolders** to browse without a depth limit. Turn on
**Include hidden files and folders** to include names that start with a
dot, including hidden subfolders within the chosen depth. The native
picker controls which names it displays independently of this setting.

Folder browsing always skips files whose names start with `._`, even
when hidden items are included. macOS uses these names for AppleDouble
metadata files. PureViewer checks only the name, so genuine images with
this prefix are skipped too. Open those files directly to view them.
Folders with this prefix follow the usual hidden-folder setting.

Select **Choose Folder…** to proceed to the native picker, or use
**Cancel** or Escape to close the options. The depth and hidden-file
setting apply to every selected folder. The usual
[folder notification limits](technical-notes.md#folder-notifications) apply.

On the command line, use `pview --include-hidden photos/` for direct
images or `pview --include-hidden --max-depth 2 photos/ scans/` for one
level down. The flag also works with `-r` and requires explicit paths.
Live updates, Refresh, Hard Refresh, saved galleries and restored tabs
keep the collection’s choice. Each new folder selection starts with
hidden items excluded.

Use separate dialogs for files and folders. To mix them, pass paths
on the command line or drop them together. See
[native dialog limits](technical-notes.md#native-open-dialogs).

Opening or dropping paths replaces only the [active tab](#collection-tabs).
Use [Add Files or Add Folders](#add-to-the-current-tab) to extend it.
Cancel the folder options or native picker to keep your current image,
zoom, gallery position and search. Leave the search field before using
the shortcuts.

On Wayland, a floating viewer can cover the file or folder picker.
If you switch back to the viewer while the picker is open, a brief hint
points you to the desktop window switcher. Use it to focus the picker,
or move the floating viewer aside and click the picker. Finish your
selection or press Escape in the picker to cancel. Tab commands in the
original viewer stay blocked until you finish or cancel.

To suggest a starting folder across launches, enable **Settings → Folders →
Remember picker locations** and choose **Save**. This is off by default.
All windows share two directory paths in [preferences.toml](#preferences-file).
File pickers remember the directory containing the first file returned.
Folder pickers remember the first folder returned.
Canceling, dropping files or launching with paths leaves both unchanged.
The native dialog can ignore the suggestion or remember its own location.

Choose **Clear both locations** and **Save** to forget both paths while
keeping the feature on. Turning it off and saving also erases both paths.
Recent images and tab recovery have separate controls.

An empty tab shows recent images below the prompt. Scroll the row or
drag the rounded scrollbar along its lower edge to see more entries.
Click an entry to open that file in single-image mode. The list keeps up to 20 distinct file paths, newest viewed first. A file on an
unavailable share is hidden until PureViewer can read it on a later empty
launch. A file that disappears after the list loads shows an error when
opened.

Right-click in a viewing or empty window and open **Options** or, on macOS,
use **File → Recent Images**. Choose **Clear Recent Images** to erase the list, or turn off **Remember Recent
Images** to erase it and stop recording. Turning it on again starts an empty
list. PureViewer stores paths locally in `recent-images` next to
`preferences.toml` and keeps thumbnail pixels in memory.

On macOS, use **Open With → PureViewer** after
[building the app](install.md#build-the-macos-app-bundle). Each Finder
request opens a new window, including while another image loads or is
fullscreen. One request containing several files or folders opens a
single selection in the order Finder supplies. Each window keeps its
own current image, zoom and pan. Separate terminal launches still run
as independent processes.

Opening a file directly starts **single-image mode**, even for a hidden
file. Navigation keys leave that image in place. Opening or dropping one
directory starts **directory mode** in the [thumbnail gallery](#thumbnail-gallery).
By default, PureViewer skips dotfiles and subdirectories. A supported extension or
recognized image header makes a file eligible. Corrupt files with supported
extensions keep their place in the sequence.

To follow new screenshots in one directory, open it with
`pview --sort newest ~/Pictures`. New images saved directly in that
directory appear automatically, even if it started empty.

Saving over a file refreshes its thumbnail and the open image. A later
write can change its position in either date order while keeping the
same image highlighted. A confirmed rename keeps the image open. When
the system reports the two names separately, PureViewer treats them
as a removal and an addition.

Deleting the open image or moving it out of the folder returns you to the
gallery. Giving it a hidden name does the same when hidden items are excluded. If the highlighted image
disappears, the highlight moves to the next surviving image in the old
order, or the previous one at the end. An empty folder continues to
watch for new images.

Passing several paths starts a **selection** in one window. For example,
`pview -g cats/ favorite.jpg dogs/` opens the gallery. Without `-g`, a
command-line selection opens in image view. A single directory opens in
the gallery by default.

In Original order, the example shows the eligible images in `cats/`,
then `favorite.jpg`, then the eligible images in `dogs/`. Each directory
starts in shallow filesystem order. Repeating a file or directory keeps
each occurrence. An empty directory contributes no initial cells.
Unavailable inputs can show an error placeholder. If the selection
contains only empty directories, the viewer shows the empty-directory
explanation.

PureViewer watches the direct children of each explicitly opened
directory in a shallow selection. In Original order, new images go at
the end of their directory’s group, including each group for a repeated
directory. **Name**, **Folder, then Name** and the date sorts place changes
across the whole selection, with ties in source order. Shuffle appends
new images and keeps the relative order of existing ones. Explicit file
entries keep their places in the source order through folder changes,
even when a file also appears in a directory’s group. Passing a file on its
own adds only that file to the session. Standard-input browsing takes a snapshot
of each directory it expands.

With `-r` or a positive `--max-depth`, PureViewer watches for changes
within the chosen depth as it discovers images. Windows in one process
share a limit of 4,096 distinct directories, including roots and empty
folders. On macOS, each collection can watch up to 64 distinct
recursive roots. Subdirectories within a root do not use additional
streams. A root that exceeds a limit or loses coverage stays browsable
as a **Snapshot**. You still get every readable image within the depth
limit. Other covered folders keep updating. Shallow browsing uses
separate watches.

Right-click and uncheck **Options → Live Updates** to pause automatic
folder changes in this tab. The initial scan still finishes. Other tabs
can keep watching the same folders. With [Show File Info](#file-information)
on, **Live updates paused** shows in both views. Refresh and Hard Refresh
still work while paused. Check **Live Updates** again to catch up in the
background and resume watching.

New tabs start with updates on. You can turn them off in an empty tab or
while viewing individual files to skip watching the next folder you open.
The choice stays with the tab when you replace its contents, save a gallery
or restore previous tabs.

Press **F5** or choose **Refresh** from the right-click menu in the
gallery or image view to check explicitly opened folders for missed
changes. This includes empty folders and folders that become
unavailable after opening. A path already missing when opened is
handled as an unavailable input.

**Snapshot** means changes between scans can go unnoticed. The status panel follows [Show File Info](#file-information)
in both views. Press `i` to show or hide it, even in an empty recursive
folder after discovery. With the panel hidden, F5 and the right-click
menu still work. Long scans show **Refreshing… 4,218 checks** in the
position area. In the status panel the count appears above **Checking…**.
Each file checked counts, including files skipped as unsupported and
files reached through overlapping folders. **Catching up…** counts
checks separately when a restored watch needs a second pass. Both
counts appear if one folder catches up while another is still scanning.

Click **Refresh** in the status panel to check all folders.
The button shows **Checking…** while the scan runs. A sort can use this
space for its progress cue. When Live Updates is on, Refresh retries
folder watches and clears the warning when coverage returns. If the
limit is still exceeded,
open a smaller tree or use a lower depth limit.

Open the status with a click, or use Tab and Enter. For multiple folders,
the details identify each input by its position in the original list,
counting files too. If a folder is unavailable or some items could not
be checked, restore access and retry. In very short windows the panel
can shrink to just **Refresh**. Close gallery search or enlarge the window
to see the details.

Recursive browsing uses the same depth and exclusions as when you
opened the collection. A limit of zero leaves no folders to refresh.
Standard-input browsing has no folder refresh.

The check runs in the background. You can keep browsing the last
usable grid. A surviving occurrence stays highlighted unless the
[gallery is following the top](#thumbnail-gallery).

Ordinary Refresh reuses cached images when their file metadata looks
unchanged. If a replacement still looks stale, use **Hard Refresh** with
**Ctrl+F5** on Linux or **Command+Shift+R** on macOS. It checks the same
folders, retries watches when Live Updates is on and reloads the current image
even when the name and metadata match. It discards this window’s cached
previews and prefetched images and rebuilds thumbnails as they come into
view. It cannot force a mounted filesystem to return fresh bytes.

If **Folder unavailable. Refresh to retry.** appears, restore access and
try Refresh again. Unreadable subfolders keep their previous entries.
Refresh still checks accessible siblings. PureViewer also checks
affected folders automatically when it detects lost notifications. Some filesystems (including network shares)
can miss changes silently. Use Refresh when an expected update is absent.
See [folder notification limits](technical-notes.md#folder-notifications).

Use `pview -r ~/Pictures` or `pview --recursive ~/Pictures` to include nested
images. A single directory still opens in directory mode. Each directory in a
selection expands in place. PureViewer follows filesystem order and
finishes each subdirectory before moving to the next sibling. It skips hidden
descendants by default and always skips descendant directory symlinks and
unreadable subdirectories. Explicit files and roots keep their normal behavior, so
`pview -r cats/ "favorite image.jpg" dogs/` still keeps the explicit image between
the two trees. In Original order, the first eligible image is available as soon as
PureViewer finds it. New images follow in the order the filesystem returns
them. This sequence can differ between launches.

Use `--max-depth N` to limit recursive browsing. Each supplied path starts
at depth 0, and each step counts, including the filename. A limit of 0
keeps only explicit files, without listing any directory. With directories
alone, the viewer reports that there are no supported images. A limit of 1
includes direct children. A limit of 2 also includes files in immediate
subdirectories. Each repeated or overlapping root starts a new count and
keeps its own occurrences.

```sh
pview --max-depth 0 favorite.jpg root/
pview --max-depth 2 root/
pview -g --sort name --max-depth 2 cats/ favorite.jpg dogs/
```

Supply the option once with a separate unsigned decimal number from 0 to
4294967295. Leading zeros are allowed. The limit applies to all paths
and implies `-r`. Combining it with `-r`, `--recursive`, `-rg` or `-gr` in
either order keeps the limit. Plain `-r` remains unlimited.

While viewing an image in a directory or selection, press unmodified
Right or Enter to advance and Left to go back. Navigation wraps at either end. Space and Backspace leave the
current image in place. Moving to a different image clears pan and
restores the selected sizing mode, including when navigation wraps.

Drop local files or directories onto the viewer to replace the session
and return to Fit to Window. The window keeps its size. A multi-item
drop uses the order supplied by your file manager.

## Collection tabs

Move the pointer to the left edge in the gallery, image view or an empty
window. The list floats over the current view. A filled dot marks the
active tab. Rings mark the others. Click a dot or name to switch, or
**+ New tab** to start with an empty tab. Scroll over the list to see more
tabs. The count includes images outside the current search. Narrow windows
may hide counts and shorten names.

By default a narrow strip of dots stays visible in the gallery and in
empty tabs. Hover over the strip to expand it in place. Click a dot to
switch or **+** to add a tab. In image view, move to the left edge to
show the list. Move away to hide it again. The expanded list keeps the
same size and spacing when you switch between views.

The strip stays centered when File Info changes. Short windows show a
subset of tabs. If controls cover the active dot, only that dot appears
in the remaining space. Press F6 if there is no room for a dot.
When the strip is enabled, F6 also works from gallery search.

Each row can show up to three small previews from thumbnails the gallery
has already loaded. Click a preview to switch tabs. Empty spaces are
normal for images you have not browsed, during refresh or when memory
is tight. Small windows hide the previews.

Drag a dot, name or preview up or down to reorder tabs in this window.
The other rows move aside to show where the tab will land. Hold near the
top or bottom of the tab list to scroll. Press Escape or release outside
the list to cancel. Moving a tab keeps the same collection active.
Keyboard shortcuts, saved tab sets and restored tabs follow the new order.

Click **…** or right-click a row for **Edit Tab…**, **Manage Tabs…** and
**Close Tab**. The tab list stays visible while you choose. Editing or
closing an inactive tab keeps your current view.

In **Edit Tab**, choose a preset or the multicolor circle for a custom
color. Enter a hex value, use the picker or [pick a screen color](#change-the-background).
Choose **Apply** to preview
it in the editor. Choose **Save** or press Enter in the name field to keep
the changes. **Cancel** discards the draft. The background stays unchanged.

For keyboard access, press F6, then use Up
or Down to move through the rows. Tab and Shift+Tab also work. Page Up
and Page Down move by a screenful. Home goes to the first tab and End
goes to **+ New tab**. Press Enter or Space to select, F2 to edit or
Escape to dismiss the list. For other tab shortcuts, leave the search
field with Down or dismiss any open dialog first.

| Action | macOS | Linux |
| --- | --- | --- |
| Open Tab Manager | Command+Shift+K | Ctrl+Shift+K |
| Open an empty tab at the end | Command+T | Ctrl+T |
| Next tab, wrapping to the first | Ctrl+Tab | Ctrl+Tab |
| Previous tab, wrapping to the last | Ctrl+Shift+Tab | Ctrl+Shift+Tab |
| Switch to a tab by position | Command+1 through Command+8 | Alt+1 through Alt+8 |
| Switch to the last tab | Command+9 | Alt+9 |
| Close the active tab | Command+W | Ctrl+W |
| Reopen the last closed tab | Command+Shift+T | Ctrl+Shift+T |

Count from the top of the tab list. With ten tabs open, Command+9 on
macOS or Alt+9 on Linux selects the tenth. Choosing the current tab or
a position that doesn’t exist leaves your view unchanged. Selecting an
[unloaded tab](#restore-previous-tabs) starts loading it.

Search for **Tab** in [Settings → Shortcuts](#customize-keyboard-shortcuts)
to change the shortcuts for opening, switching, closing and reopening
tabs. They also work on empty tabs. Each position and **Switch to Last Tab** can
have its own keys. If you already use a numbered shortcut for another
action, that assignment takes priority. Removing a shortcut leaves the
corresponding menu command available on macOS.

Open a file, choose a recent image or drop a folder into the empty tab.
Each tab keeps its order, search filters, scroll position, highlighted
occurrence, view, rotations, zoom and pan. Switching keeps the window
size and pin setting. Closing a tab selects the next tab, or the previous
one at the end. Closing the final tab closes the window.

To undo a close, right-click and choose **Open → Reopen Closed Tab**
or use **File → Reopen Closed Tab** on macOS. Each press of the shortcut
brings back one tab in its former position and selects it. If that position
no longer exists, the tab goes at the end. The command is disabled when
there are no more tabs to reopen or while that window is waiting for a
file or folder picker. Finish or cancel the picker to reopen a tab.

Each window remembers its last ten closed tabs, including empty tabs,
until you close the window. Standard input streams cannot be reopened.
This works even with [Restore previous tabs](#restore-previous-tabs) off.

PureViewer reads files and folders again. It restores the tab name, color,
sort mode, search and selected image, and keeps the scroll position or
image rotation, zoom and pan when possible. A shuffled order can change.
If some sources or the selected image have disappeared, a notice names
the first one PureViewer could not restore. If the whole folder is empty
or unavailable, the reopened tab shows an error.

PureViewer keeps watching inactive tabs with Live Updates on. On return it checks
the names that changed while you were away. Quiet, fully watched folders
skip a scan. If notifications were lost or a folder shows **Snapshot**,
PureViewer checks for missed changes at the original depth. Press **F5**
to [retry coverage](#open-files-and-directories) or pick up a network
change that produced no notification.

On return, the gallery checks visible files and can reuse recently seen
thumbnails. Slow storage can delay these checks. If memory is tight, older
thumbnails may need to load again. Animations stop when you leave and start
over on return. A pipeline keeps delivering paths while you browse other tabs.

### Tab Manager

Choose **Manage Tabs…** on a tab or **File → Tab Manager…** on macOS.
If you assigned the shortcut to another command, your assignment takes
priority. Each manager belongs to one viewer window.

![Tab Manager showing four open tabs and a preview of the current tab beside the list](../assets/Tab-Manager.png)

- In **Open Tabs**, select a row to inspect it. Double-click or choose
  **Switch to Tab** to visit it. For the current tab, choose **Show Tab**.
  Clear the search before dragging rows to
  reorder them. Previews use images already available in memory.
- Search **Open Tabs** by tab name, folder path or selected filename.
  Capitalization does not matter. The second line shows the matching
  location, even for renamed tabs. Hover over a shortened location to
  read its path. Choose **×** to clear the search and keep the inspected
  tab selected. **Locations** lists matches first.
  Expand **File names** to inspect selected files grouped by folder.
  Use **Next** and **Previous** for long lists.
- **Loaded subfolder** means a recursive tab has discovered images there.
  Search uses only paths already in memory. An unloaded tab shows its
  stored inputs as **Opened path** until you visit it. Unavailable inputs
  also keep this label when their type is unknown. Searching here
  leaves each tab’s gallery search unchanged.
- In **Saved Galleries**, select a set to inspect its tabs. Choose **Open
  Gallery** to add it to this window or **Update…** to replace the saved
  set. Use **…** for Rename and Delete. **Save All Tabs…** makes a new set.
- Search within either list. Use Up and Down in search, then Enter to
  open the selection. In a narrow window Enter shows the details first.
  Choose the action in the detail pane
  and use **Back** to return.
- **Cancel** abandons an edit and returns to the previous selection.
  Escape steps back. Escape or closing the window prompts before discarding
  unsaved changes. Choose **Keep Editing** to return to the draft.

### Add to the current tab

In a file or folder tab, right-click in the gallery or image view and
choose **Open → Add Files…** or **Open → Add Folders…**. On macOS, use
**File → Add Files…** or **File → Add Folders…**. Piped lists do not offer
these commands.

**Add Folders…** uses the same [depth and hidden-file choices](#open-files-and-directories)
as **Open Folder…**. Each batch of folders shares the choices
you make for that batch. Earlier folders keep their own settings.
Adding the same folder with identical options skips it. On macOS,
adding the same root with different options can use another of the
collection’s 64 recursive root streams. See
[folder notifications](technical-notes.md#folder-notifications).

PureViewer skips image paths already in the tab, including overlaps between
folders, and keeps any repeated entries that were already there. New
images follow the current sort order. In **Original** order, new inputs
go at the end in the order returned by the picker. The current view,
selection, search and Live Updates setting stay in place. Other tabs
stay intact.

Added inputs are included in Refresh, subsequent [saves](#saved-galleries)
and [tab recovery](#restore-previous-tabs). To change an existing named
save, use **Update from this window…**.

### Saved galleries

Open **Saved galleries…** from the empty view or use [Tab Manager](#tab-manager).
Leave the text field or close any open dialog before using Command+K
on macOS or Ctrl+K on Linux to open Quick search. Type part of a saved
gallery name, custom tab name or original path. Quick search also finds
commands by name. Use Up and Down to highlight a
result, Enter to run it and Escape to dismiss Quick search.

Choose **Save all tabs…** to save every reusable tab in this window,
even when only one tab is open. Save any edits to the tab name or
color before using this command from the tab controls. PureViewer
suggests an available name, such as **Favorites 2**.
Names must contain text and be unique regardless of case or surrounding
spaces. The save form shows how many empty tabs, pipelines and tabs
with unsupported paths were skipped.

A save keeps the original inputs, folder options, Live Updates, search,
sort, tab names and colors, tab order and active tab. Turn off **Remember
current image** to reopen without the saved image selection. Folders reopen with their
current contents and Shuffle creates a fresh order. Missing inputs may
show an error while you continue to use the other tabs.

Except with Shuffle, you can browse a reopened gallery while discovery
continues. PureViewer highlights the remembered image when it appears
in the sorted results. If you navigate, scroll or search first, your
choice takes precedence. If the image is gone, the first match is used.

Select a saved gallery to add it to this window. The first collection
uses the active tab if it is empty. The other collections go at the
end in order, and any existing collections stay open.

In Quick search, use **…** beside a saved gallery to rename, delete or update it. Choose
**Update from this window…** to replace its tabs and keep its name. The
confirmation shows the old and proposed tab counts and any skipped tabs.
It includes every reusable tab in this window, including tabs opened
separately. Use **Remember current image** as in **Save all tabs…**. You
need at least one reusable tab to update. Choose **Cancel** or press
Escape to keep the saved tabs. If the library changed in another window
or the write fails, PureViewer shows an error and keeps the last
successful save.

Opening a saved gallery and changing its tabs keeps the saved entry as it
was until you explicitly update it. The
[local saves file](technical-notes.md#saved-galleries-storage) is separate
from recent images and automatic tab recovery.

### Restore previous tabs

Turn on **Settings → Window → Restore previous tabs** and choose **Save**.
This is off by default. Close a window containing at least two reusable
collections, then launch PureViewer without paths to reopen them.
Closing a single collection, an empty window or all tabs one by one
keeps the previous record. When quitting several windows together on
macOS, the most recently focused eligible window wins.

A file, folder, Finder request or pipeline opens on its own. To bring back
the previous tabs alongside it, open a new tab and click **Restore previous
tabs**. The first collection uses that empty tab and the rest go at the end.
The button stays hidden while a tab from that restore remains open.

By default, only the last active tab loads when you restore a window.
Other tabs show a gray dot and **Unloaded** in the expanded tab strip and
Tab Manager. Hovering, editing, reordering or saving them leaves their
files untouched. Switch to a tab to read its folders and start live updates
if enabled. If a tab points to one unavailable folder, the error appears
when you switch to it. In a mixed selection, a saved search can hide
unavailable entries. You can quit and restore again without visiting every tab.

To load all tabs together on the next restore, turn off **Settings → Loading
→ Load restored tabs on selection** and choose **Save**. Opening a saved
gallery explicitly always loads all its tabs.

PureViewer remembers tab order, active tab, names, colors, searches, sort
order, folder depth, the original paths and the current image. Folder
contents are read again and Shuffle creates a fresh order. When paths
repeat and folder contents change, the same image may be highlighted at
a different occurrence. If a highlighted folder image has disappeared,
the first available image takes its place. A missing
explicit path may show an error. Reconnect unavailable storage and reopen
the affected path. Zoom, pan and rotations start fresh. The viewer reports
how many tabs it skipped, including empty tabs, pipelines and collections
with paths that cannot be represented as UTF-8.

These details stay in a private local file alongside
[preferences.toml](#preferences-file). They can include sensitive filenames
and search text. Turn off **Settings → Window → Restore previous tabs**
and choose **Save** to remove the record.
Recent images have [separate controls](#open-files-and-directories).
See [recovery storage](technical-notes.md#recovery-storage) for limits.

## Experimental video playback

To browse clips alongside pictures, [install mpv](install.md#optional-video-support)
and turn on **Settings → Experimental → Video playback**. Save, quit
PureViewer completely and reopen it. The same restart applies when you
turn playback off. New installations start with video disabled.
If Settings reports that playback is unavailable, you need a
[build with video support](install.md#optional-video-support).

For a [custom installation](install.md#optional-video-support), use
**Choose libmpv…** in the same panel. Cancelling the picker keeps the
current choice. **Use automatic lookup** clears the custom path.
Both changes take effect after Save and a full restart. The library
selection is independent of remembered file and folder locations.

**Limit video resolution to 1,280 px** is on by default. With video
playback selected, clear this checkbox in **Settings → Experimental**
to request the original display size. Save, quit and reopen PureViewer.
Larger frames use more CPU, memory and GPU upload bandwidth. Playback
can slow down, particularly at 4K. [Renderer limits](technical-notes.md#video-playback)
still apply. Use File Info (I) to check the rendered size and, when
reduced, the original size. Gallery previews and image memory settings
stay unchanged.

Use trusted local files. Even the still previews in a folder can use
significant CPU and memory beyond the image budget. Some memory can
remain in use until you quit.

Open a folder with WebM, MP4, MKV or MOV files. The gallery shows still
previews with a filmstrip in the top left. Animated images have a play
triangle there, and still images have no marker. Open a clip to play it
on a loop. New tabs start muted.
Sound and volume follow the tab while you browse. Clips without an audio
track stay muted and leave that choice intact for the next clip.
Leaving the clip stops
playback. Returning starts it from the beginning.

Move the pointer to show the playback bar. Use the left button to
pause or resume. The bar shows elapsed time and the total duration when
known, for example `0:38 / 2:48`. Click or drag the timeline to seek, even
while paused. As you drag, the time on the left shows your target.
Narrow windows hide the total first, then the elapsed time to leave room
for the controls.
When available, a subtle segment ahead of the playhead shows roughly how
far the player has read ahead. Seeking within that segment can still take
time. While you seek, the thumb follows your target and the segment stays
at its last reported position. It disappears if the player reports
no new estimate shortly after the seek.
Click the speaker to toggle mute or raise the volume
to turn on sound. The bar disappears with the idle pointer. Keyboard
playback controls leave it hidden. To [change the playback keys](#customize-keyboard-shortcuts),
search for **Video** in **Settings → Shortcuts**.

The playback bar shows a **Tracks** button when the clip has more than
one embedded audio track or any embedded subtitles. Open **Tracks** to
choose under **Audio** or **Subtitles**. A check mark shows each active
choice. Playback starts with the first embedded subtitle track marked
as default, or with **Off** if none is marked. Track choices apply to
the current playback and reset when you reopen the clip. Sound and volume still
follow the tab. In very narrow windows, the bar keeps the mute button
and hides the volume slider. The controls can cover subtitles. Move the
pointer off the bar and let it hide to see the picture.

| Key | Action |
| --- | --- |
| Space | Pause or resume |
| Comma / Period | Pause and step back or forward one frame. Hold to repeat. Release to stay paused, then press Space to resume. |
| J / L | Seek back or forward five seconds. Hold to repeat. |
| M | Toggle mute |
| V | Turn subtitles off or restore the last selected track for this playback. If none has been selected, turn on the first embedded subtitle track. |
| Left / Right | Browse the collection as usual |

Comma stays on the first frame. At the last frame, period can loop
to the first frame and pause there. Stepping backward may be slow when
the decoder needs to read many frames from an earlier keyframe.
While you hold a key, the viewer drops excess repeats so they don’t
pile up after release.

For full player controls, right-click the clip and choose **Open Externally**.
PureViewer asks the system to open the original file in its default app.
Codec support depends on your installed library. If a clip cannot play,
you can keep browsing. See [playback limits](technical-notes.md#video-playback).

## Animation controls

An animated GIF, WebP or APNG starts at the beginning each time you open it. Zoom, pan
and rotation stay in place as frames change. Each window plays independently.
Returning from the gallery starts playback again. The gallery and recent
images mark animations with a play triangle. By default, both show the
first frame.
PureViewer recognizes APNG in both `.png` and `.apng` files. If a separate
default image is present, playback and thumbnails skip it.

| Key | Action |
| --- | --- |
| Space | Pause or resume playback |
| Home | Restart playback |
| Comma | Pause and step back one frame |
| Period | Pause and step forward one frame |

With system key repeat enabled, hold Comma or Period to keep stepping
at the rate set in your keyboard settings.
Stepping wraps at both ends and playback stays paused on release. Slow
seeks can limit the stepping rate. The context menu also offers Pause or
Resume and Restart. Playback follows the file’s loop count and stops on
the last frame. Space starts a finished animation again.
See [playback limits](technical-notes.md#animation-playback) for large files and
minimized windows.

## Sort a collection

Pass `--sort` before the paths or the final `-`. The choice overrides the
saved order for this launch only. For a single directory, the
[preferences file](#preferences) accepts `directory_sort = "original"`
or any other method listed below. Explicit lists, multiple directories
and pipelines default to Original order.

| Method | Order |
| --- | --- |
| `original` | Keep argument or pipe order and expand folders in filesystem order. |
| `name` | Compare filenames across the whole collection by byte, treating digit runs as numbers so `photo2` comes before `photo10`. |
| `folder` | Group images by parent folder, then sort filenames naturally within each folder. |
| `newest` | Use most recently modified files first. |
| `oldest` | Use least recently modified files first. |
| `shuffle` | Choose one random sequence for this session. Navigation wraps through that same sequence. |

**Folder, then Name** compares parent paths component by component across
the whole collection. It shows a folder’s direct images first, then visits
each child folder and its descendants before the next sibling. The same
numeric comparison as **Name** applies to both folder and file names.
Explicitly opened files join their parent folder’s group.
This sort compares the collection’s paths without consulting the filesystem
to resolve symlinks.

![The macOS Sort by submenu with Original order selected and Folder, then Name among the six choices](../assets/Sort.png)

For example, `pview -rg --sort folder collection/` gives this order in a
collection with a cover and two numbered albums.

1. `cover.jpg`
2. `Album 2/page2.jpg`
3. `Album 2/page10.jpg`
4. `Album 2/Extras 3/page1.jpg`
5. `Album 10/page2.jpg`
6. `Album 10/page10.jpg`

Time comes from the filesystem, independent of EXIF. Ties keep their
source order. Missing keys come last, also in source order. Failed images
and duplicate paths remain separate entries. In the gallery, **Name**,
**Folder, then Name**, **Newest first** and **Oldest first** show sorted
batches while discovery continues. With a sorted launch directly into
image view, PureViewer waits for the full collection before opening the
first image. Shuffle also waits for the full collection in the gallery,
including EOF for pipes. Original displays entries as they arrive.

Right-click an image, a gallery cell or an error placeholder in the
collection and open **Sort by**. Switching methods keeps the current
occurrence selected, including when a path appears more than once.
Choose **Original order** to return to the exact source sequence without
rescanning folders or reading stdin again.

Choosing **Shuffle** while browsing puts the current occurrence first.
Choose **Reshuffle** in the same submenu for a fresh sequence with the
current occurrence first. Only the method is remembered. A new launch
in Shuffle starts with a new random order.

You can keep browsing while discovery runs. During discovery a pending
sort shows **Sorting…** or **Shuffling…** beside the gallery count after
a short delay. After discovery, a slow change of order temporarily
replaces the position in both views when [File Info](#file-information)
is on. Each new request starts its own count.

- **Reading dates… 56 / 80** includes missing dates. **Sorting…** can
  follow while PureViewer puts the entries in order.
- **Sorting names… 42,000 / 800,000** counts entries in sorted batches.
  **Merging…** counts positions in the final merge when it takes long
  enough to see. These stages can pause while smaller batches merge.
- **Shuffling… 800,000 images** shows the collection size for Shuffle
  and Reshuffle.

Switching tabs keeps the dates already read. The active tab gets priority.
Other date sorts can finish in the background, and you’ll see the updated
grid when you return.

In a loaded gallery you can keep browsing the old grid until the latest
order is ready. The grid changes once and keeps the image you scrolled
to at the same height where possible, even if the highlighted image is
offscreen. Press Home while sorting to follow the new first row instead.
Choose **Original order** to cancel a pending sort and restore source order.

A **Sort by** choice made while browsing one directory also changes
`directory_sort`. It applies to future single-directory sessions,
including recursive launches. Opening a selection or reading a pipe
leaves this preference alone.

## Browse paths from a pipeline

Use `-` as the sole path source to open paths from standard input. Each
newline separates a path. Use `-0 -` with a NUL-delimited producer when a
filename may contain a newline. Neither form accepts positional paths or
the recursive flags `-r`, `--recursive` or `--max-depth`.

```sh
find ~/Pictures -type f -iname '*.jpg' | pview -
find ~/Pictures -type f -iname '*.jpg' -print0 | pview -0 -
```

By default PureViewer keeps the input order, including repeated paths,
and expands each folder in shallow filesystem order at its position. The viewer can display the
first image while the pipe stays open. New paths extend the selection without
resetting the current image, zoom, or pan. Navigation wraps through the paths
received so far. Empty records are skipped and a final nonempty record can
end at EOF without a separator. A drop replaces the stream's session. You
can close the viewer while the producer is still paused. Use
`pview -g --sort newest -` to browse a gallery ordered by modification
time while the producer sends more paths.

Use `./-` to open a file named `-` directly. Paths read from the pipe are
literal, including paths starting with a dash.

## Thumbnail gallery

One directory opens here automatically, including with `-r`. Files,
multiple paths and pipelines start in image view unless you specify
`-g` or `--gallery`. Combine the flags as `-rg` for recursive browsing.

**Settings → Gallery → Animated thumbnails** controls GIF, animated WebP
and APNG previews. **Still** (the default) shows the first animation frame.
Choose **Hover** to play the file under the pointer, **Selected** to follow
the outline or **Visible** to play previews in grid order. The play marker
stays visible in every mode. Folder covers stay still.

**Upgrading from GIF thumbnails?** Your saved choices take effect immediately
for all three formats, including **All** and disabled file limits. Mixed
folders may show more motion and use more CPU, memory and network bandwidth.

**Visible** shares one **Preview limit** of **2**, **4** (default), **8**,
**16** or **All** across the three formats. For example, with **2**, a
WebP animation and an APNG at the start of the grid can fill both slots.
**All** removes only the count limit.

**Parallel decoding** lets **Visible** prepare 1 to 16 previews at a time
(default 4). More workers can start previews sooner, but use more CPU,
memory and network bandwidth. Fewer workers can still prepare every
eligible preview in turn. This setting leaves the preview limit and
image memory budget unchanged.

**Limit large animations** is on by default for **Hover**, **Selected** and
**Visible**. Turn it off to try files beyond the
[per-file limits](technical-notes.md#animated-thumbnails). Large animations
can use more CPU and delay other previews, especially on network drives.
Previews still leave half the image memory budget available for other work.
If a preview does not fit, its thumbnail stays still. You can raise the
budget in **Settings → Loading** and restart PureViewer.

Choose **Save** to apply the change here. Other windows update on focus.
PureViewer remembers the limit even when you change modes. Previews stop
while scrolling, when you switch tabs or when the window loses focus.
Opening an animation starts regular playback from the beginning.

The first gallery asks for most of the available screen space. Resize a
floating gallery to set the size for future galleries on this computer.
PureViewer remembers the width and height in logical points across windows
and restarts. A smaller screen can limit the opening size without replacing
your preference. New image windows also use this size by default. On Wayland, an
empty window also opens at gallery size. Resizing an empty window or an
image view leaves the gallery preference alone. See
[window sizing](technical-notes.md#loading-and-window-sizing) for platform limits.

By default, the gallery, empty prompt and images on opaque backgrounds
share rounded corners and a thin white outline. This includes new windows
and blank tabs. If the empty
prompt is too short to show all actions, scroll below the grip to reach
them. Gallery thumbnails sit flush with the edges. The selection outline appears
only along thumbnail sides away from the window edge, and the window outline
remains visible. Drag the grip at the top center to
move a floating window. In short windows, the grip can move beside the
search field. Click the top-right × to close the window. Both controls
use the tab strip’s colors and follow the current [appearance](#preferences),
including system changes in **Auto**.

In image view, the grip and × fade with the idle pointer after two seconds.
The rounded outline stays in place. Move the pointer to bring the controls
back or hover over either control to keep them visible. Navigating with the
keyboard leaves hidden controls hidden. The **Transparent** background in
image view and fullscreen in either view hide the whole frame. Turn off
**Settings → Window → Show rounded window frame** to hide the outline and
controls throughout the viewer and restore the gallery inset.

Press `g` to switch views without changing the window size. Escape returns
from a photo or video to the gallery, keeping fullscreen, the current folder
and any search. The grid highlights the occurrence you were viewing, even
for repeated paths. This also works for an image still loading or one that
failed to open. A file opened directly has a one-item gallery.

Returning to the gallery stops video playback. To leave fullscreen and keep
watching from the same point, press `f`.

During discovery, the top-left overlay in both gallery and image view shows
**Loading… 42 images**. The count includes repeated paths and updates
independently of thumbnail loading. When you open a single folder and
the count stays at zero for half a second, **Waiting for folder…**
appears until discovery finds an image or finishes. If progressive sorting is still
catching up after discovery, the overlay shows **Sorting… 56 / 80**,
with the number of images in the sorted grid followed by the total
discovered. Opening a thumbnail keeps the count visible over the image,
even with **Show File Info** off. You can click or scroll through the
overlay. When the grid catches up, the count gives way to the position
if File Info is on. Replacing the collection clears the count.

Once the grid has caught up, new files can appear without flashing the
sorting count. The count appears only if sorting those arrivals takes
150 ms or longer. With **Show File Info** on, the position stays visible
until the count appears.

With **Name**, **Folder, then Name** or either date order, the gallery
follows the top during discovery and as new images arrive. The first cell
stays highlighted until you scroll, navigate, open an image or change the
sort. Scrolling stops following even at the top. Hovering keeps the
current behavior. Press Home to follow the top again. Later sorted batches preserve your
place and the selected occurrence, including repeated paths. The grid
holds steady during a press, while a context menu is open, or while you
drag the scrollbar or a file. An open image stays selected as the order
changes. During initial discovery in Original order, the grid follows the
scrollbar thumb as rows arrive during a drag. Automatic changes after
discovery wait for the drag to finish. If the source changes before a
drag or **Copy Image** can start, try again on the updated thumbnail.

With **Show File Info** enabled, the gallery shows the highlighted cell’s
position in the current order, such as **1,234 of 1,000,000**. Repeated paths
and unavailable thumbnails each occupy a position. The gallery ignores
`i` during discovery and while its sorted grid catches up. The position
appears automatically when the grid is ready.

Press `i` after discovery in the gallery or in image view to toggle the
same saved [Show File Info setting](#file-information).

![A translucent loading count floats over the first of eight thumbnails](../assets/Loading.png)

_The gallery can display thumbnails while discovery continues._

```sh
pview -g cats/ favorite.jpg dogs/
pview -rg ~/Pictures
find . -type f -iname '*.jpg' -print0 | pview -g -0 -
```

- Scroll with the mouse wheel or trackpad. Use the arrow keys to move the
  outline. Click a cell or press Enter to open it in the selected sizing
  mode, even for the current image. If you haven’t moved the selection,
  press `g` to return with your previous zoom. A cross marks unavailable thumbnails. Open one to try
  the regular viewer, which may display a reduced image or an explanation.
- A click that focuses an inactive gallery leaves the outline in place.
  Click again to open the cell. If moving the pointer already focused the
  gallery, the usual [search focus rules](#search-the-gallery) apply.
  A very quick entry and click can count as
  a single activation. You can still drag a file on the first press.
- Home and End select the first and last available cells in the current
  order. During discovery, Home resumes following the top and End moves
  to the last available cell. Page Up and Page Down
  move by a screenful of rows without wrapping, keeping the column when
  possible. On compact Mac keyboards, use Fn + Left or Right for Home or
  End and Fn + Up or Down for Page Up or Page Down.
- If an uncropped thumbnail is ready, you can zoom and pan the preview
  while the image opens. The [loading dots](#loading-and-errors) stay
  hidden while you have a preview. Only a completed image
  can enter recent history. When you open an animation, the preview in image
  view stays still until playback starts and the controls become available.
- Press `g` to switch back. The grid highlights the current image and
  scrolls only as needed to show it. Viewing thumbnails alone leaves
  recent image history unchanged.
- Move the pointer to the right edge to expand the scrollbar. Drag the
  rounded thumb or click the track to jump through rows without changing
  the current image. The scrollbar fades after a pause and disappears
  when all rows fit.
- Left-drag a thumbnail into another app that accepts files, such as a
  Firefox upload area. The app receives a reference to the original file,
  including animation, even if another cell has the outline. PureViewer
  offers one file for copying and leaves the grid and selection in place.
  The destination decides whether it can read or upload the file.
  On macOS and native Wayland, a preview of the pressed thumbnail
  follows the pointer when the thumbnail is ready. The preview keeps
  the thumbnail’s size and square crop, with the point you grabbed
  under the pointer. Dropping back into the same viewer leaves the grid
  open. You can cancel with Escape where supported.
- Left-drag gaps or other empty space to move a floating gallery window.
  To start over a thumbnail, hold Command on macOS or Alt on Linux
  while starting the drag.
- Use `+` and `-`, Ctrl+scroll on Linux or Command+scroll on macOS to change
  the preferred square cell size. PureViewer saves `thumbnail_size` in
  preferences. Choose 128, 192, 256 (default), 320, 384 or 512 logical
  pixels. The grid fits whole columns across the window, adjusting cell
  size without changing your preference. As images arrive, they fill
  empty slots without resizing earlier cells.
- Choose **Settings → Gallery → Spacing** to change the gap between
  thumbnails. **Compact** (4 pt) is the default. **Comfortable** (8 pt)
  and **Spacious** (16 pt) give you more room to drag the window.
  Changing spacing keeps the column count and the current scroll anchor.
  PureViewer saves the gap in logical points as `thumbnail_spacing`.

### Browse folders in a tab

Press **D** or click the **folder** button at the bottom right of the
gallery to group the files already loaded in this tab. Try it after opening
a folder with **All subfolders**. Switching views does not scan the disk or
change which files belong to the tab.

Change **Toggle Folder View** in **Settings → Shortcuts**. If you already
use D in the gallery, your shortcut keeps it. While typing in search,
press Down to focus the grid before using the shortcut.

- Click a folder or highlight it and press **Enter**. Use the up tile or
  **Backspace** to return to its parent. At the top, **Backspace** returns
  to the flat grid.
- Press **D** again or click the **grid** button at any depth to return
  to the flat gallery.
  The tab remembers your place in each view until you close it. Saved and
  restored tabs start in the flat view.
- Folders always come first. **Name** and **Folder** order them by name.
  **Newest** uses the newest matching file in each folder tree and **Oldest**
  uses the oldest. Each folder shows up to three still previews and a count
  that includes matching files in subfolders.
- Files in the current folder follow the folder tiles. Gallery search filters
  both the files and the folder previews. With file info on, the counter
  includes only the direct matches. On a file it also shows your position
  among them. Opening a file keeps image navigation in that group.

### Go back, forward or up

In the gallery, use **Command** on macOS or **Alt** on Linux with these
arrow keys. Change the bindings in **Settings → Shortcuts**. If you already
use one of these combinations in the gallery, your shortcut takes priority.
You can assign another key to the new action.

| Arrow | Action |
| --- | --- |
| Left | **Back** returns to the previous folder or grid. |
| Right | **Forward** revisits a location you left with Back. |
| Up | **Up** goes to the parent folder. At the top it returns to the flat grid. |

Mouse Back and Forward buttons also work when the desktop delivers them.
While typing in search, press Down to return focus to the results first.

Each tab remembers its own visits. Back and Forward restore the search
text, options, file types, highlight and scroll position. They also remember
whether the search bar was collapsed. For example, search for a folder,
collapse the bar and enter the folder. Clear the filter there, then go
Back to see the filtered list with the bar still collapsed.

Entering a folder, going up or switching grids after Back replaces the
forward history. Scrolling, moving the highlight, editing a search and
viewing images never add visits. Closing the tab or replacing its
collection clears its history.

### Search the gallery

Press `/`, Command+F on macOS or Ctrl+F on Linux to focus the search
field. Once the field has focus, typing `/` adds it to the query.
On macOS, **Edit → Find in Gallery…** remains available from the grid
even if you change or remove the **Search Gallery** shortcuts.

The bar floats over the top of the gallery and leaves the grid
in place. Type part of a filename, including its extension if useful.
The grid updates as you type. Repeated paths keep their separate cells in the
[current order](#sort-a-collection). Search uses paths already in the
session and picks up new matches as images arrive.

As you edit or clear the text, the grid keeps the highlighted file or
folder in view if it still matches. For repeated paths, it follows the
same occurrence. If the item drops out, the highlight moves to the first
result. With no matches, there’s nothing to open. Clearing the text with
the field’s × leaves the field focused.

In folder view, search also matches folder names. For example, type
`sun` to find `Sunflowers` and open it to see its contents, even if the
files have names like `01.png`. Type filters still apply. Switch back to
the flat grid to search filenames alone with the same query.

Use the sliders button on the right to adjust filters. The panel stays
open while you make changes. Use Tab or Shift+Tab to move between
controls and Space to toggle one. From a nonempty field, the first Tab
reaches **Clear text** and the next reaches the sliders. When space is
tight, the field hides **Clear text** and Tab reaches the sliders directly.
Select all the text and press Backspace to clear it.

- **Path** searches the full stored path in either view. Use it to match
  multiple path components or folders above the collection.
- **Match Case** makes capitalization matter.
- **Type** keeps files with any of the checked extensions. Leave the
  field blank to filter by type alone. JPEG includes `.jpg`, `.jpeg`
  and `.jfif`, PNG includes `.apng`, HEIC includes `.heif`, and TIFF
  includes `.tif`. **Other** includes missing and unrecognized extensions,
  including `.heic` and `.heif` when HEIC is unavailable. For example, a
  PNG named `photo.heic` still opens and appears under **Other** in that build.
  With [video playback](#experimental-video-playback) enabled, you can
  select WebM, MP4, MKV and MOV individually or alongside images.
  The extension determines the group even if the file contents differ.

**Clear types** removes all visible type selections. Saved filters for unavailable
types stay inactive until you enable playback or switch to a build with
[HEIC support](install.md#heic-on-linux).
The × in the field clears
only the text. Escape or a click outside the panel dismisses it and
returns focus to the field. The sliders badge counts each enabled switch
and each selected type.

With the panel closed and the field focused, click a thumbnail to
highlight it and move focus to the grid. The search and scroll position
stay in place. Press Down instead to keep the current highlight.
With the grid focused, use the arrows to move or click any thumbnail
to open it. A click that activates an inactive gallery also leaves the
field, keeping the old highlight.

Press Enter from the field or grid to open the highlighted match.
Left and Right then browse matches, wrapping at either end.
Returning to the gallery keeps the search. If a tracked rename takes
the current image out of the results, it stays open until you navigate.

#### Keep results while hiding the bar

Press Escape or click the up chevron to collapse a search with text or
a file type selected. The results, highlight and scroll position stay
in place. A small pill near the top left shows the query or first file
type. Its badge counts additional filters. It stays visible with File
Info off. In narrow windows where the chevron is hidden, use Escape.

- Click the pill or use a search shortcut to edit the same search.
- Click the × on the pill or press Escape while collapsed to clear all
  filters. The × inside the expanded field clears only the text.

Escape dismisses an open menu or filter panel first. An empty search
without type filters closes in one step. Closing the search returns you
to your earlier position if you only typed. If you navigated, the gallery
keeps the occurrence you selected when possible. A replacement collection
starts with search closed.

## Copy an image

Right-click a still image and choose **Copy Image**. Wait for **Image copied**
before switching to an editor or browser that accepts PNG. In the gallery,
right-click the thumbnail you want. The highlight stays where it was.
The gallery disables **Copy Image** when you open the menu without a
copyable thumbnail under the pointer.

PureViewer reads the full image from disk and applies source orientation.
Image view also includes your rotations. Zoom, pan, gallery cropping,
backgrounds and overlays have no effect. The copy preserves transparency
and omits the filename and source metadata.

Copying an animation or a broken image is unavailable. Wait for the
thumbnail to load before opening the menu. If the file changes on disk,
reopen it before copying. A
reduced view can be copied only if the full image fits in memory. Keep the
window focused until copying finishes. On Wayland, keep PureViewer open
until you paste. See [clipboard limits](technical-notes.md#image-clipboard).

## Rotate the current image

Press `r` to turn the image clockwise or Shift+R to turn it
counterclockwise. The image context menu also offers **Rotate Left** and
**Rotate Right**. Turns apply after EXIF orientation and leave the
source file and its metadata intact. The session remembers turns by
image path while you browse. Replacing the collection or closing its tab
clears them.

The window keeps its size. Fit mode adapts to the rotated image, actual
size remains one physical display pixel per image pixel, and manual zoom
keeps the same image point centered where the pan limits allow.

## Inspect an image

Each new collection starts in **Fit to Window**. As you resize the window
or enter fullscreen, the whole image grows or shrinks to fit, staying centered
and preserving its aspect ratio.

In image view, the pointer hides after two seconds of inactivity over the
canvas, including in fullscreen. Move it, click or scroll to bring it back.
The first click or scroll still works. Browsing with the keyboard keeps
a hidden pointer out of view and leaves the two-second timer running
while the next image loads. The pointer stays visible while you hold a
button or drag, over controls, in menus and dialogs, and in the gallery
or an empty window.

Press `1` to select **Actual Size**. It stays selected as you browse the
collection until you press `0` to select **Fit to Window** again. Wheel,
pinch, and keyboard zoom change only the current view. With actual size
or manual zoom, magnification stays fixed as the window changes size.
The image recenters when it fits.

When a full-resolution still image shrinks substantially, PureViewer
automatically smooths fine patterns to reduce jagged edges and flicker.
Press `1` to inspect the original pixels. See [still image
downscaling](technical-notes.md#still-image-downscaling) for limits.

Transparent areas appear black by default. Recognized photo orientation is
applied before sizing and fitting.

| Input | Action |
| --- | --- |
| Mouse wheel or macOS pinch | Zoom around the pointer |
| Up or `+` | Zoom in around the window center |
| Down or `-` | Zoom out around the window center |
| Left drag with the entire image visible | Move the window |
| Left drag with the image extending beyond the window | Pan the image |
| Command+left drag on macOS or Alt+left drag on Linux | Move the window at any zoom |
| `0` | Fit the whole image to the window, enlarging or shrinking as needed |
| `1` | Center at actual size, one physical display pixel per image pixel |
| `r` or Shift+R | Rotate 90° clockwise or counterclockwise, respectively |
| `f` | Toggle fullscreen. On macOS, the transition starts when you release `f`. |
| Shift+T | [Keep a reference visible](#keep-a-reference-visible) where supported |
| F5 | Refresh folders at the original depth in either view |
| Ctrl+F5 (Linux), Command+Shift+R (macOS) | Hard Refresh in either view |
| Escape | Dismiss the topmost menu (including Tracks), editor or dialog. Otherwise return to the gallery, dismiss gallery search, then leave fullscreen. |
| Lowercase `q` | Close the focused window, including in fullscreen. Closing the last window quits the app |
| Command+Q on macOS | Quit the app and close all its windows |

On Hyprland, when PureViewer detects that its window is tiled, hold Alt
while dragging to move it. Ordinary drags still pan a zoomed image.
Once the window floats again, ordinary window dragging resumes. If
[tiling detection](technical-notes.md#hyprland-window-movement) is
unavailable, the usual controls apply. The window manager decides how
to handle move requests.

Each Escape press takes one step, even if held. Escape leaves a windowed
gallery or empty window in place once any menus, dialogs and
[gallery search](#search-the-gallery) are closed.

Right-click to open the context menu in image view, the gallery or an empty
window. **Open** comes first, **Options** sits directly above **Settings…**,
and **About PureViewer** and **Close** are at the bottom. Image view also
offers **Fit to Window**, **Actual Size**, and **Fullscreen**.

On macOS this menu uses the system menu controls. On Wayland a desktop
popup can extend beyond the viewer. Its submenus replace the current list.
Click the top row marked **Back** to return. The [embedded fallback](install.md#build-from-source)
stays within the viewer.

Click an item or use Up and Down to highlight it, then Enter to select it.
Use Right or Enter to open a submenu and Left or Escape to return. In a
short window, scroll to see more items. Dismiss the menu with Escape or
a click outside.

![The image context menu with Fit to Window highlighted](../assets/Controls.png)

_The macOS image menu includes Fit to Window, Actual Size and Fullscreen._

## Loading and errors

Images decode in the background. In the gallery, gray tiles mark pending
thumbnails. After 350 ms of active loading, three dots rise in sequence.
Queued tiles stay still and the dots hide during scrolling. In image view,
larger dots appear after 150 ms if there’s no preview. The dots settle
after two waves. With Reduce Motion on macOS, the gallery stays still
and image view shows “Loading…” instead.

A missing, unreadable, unsupported, corrupt, or oversized image shows an
error placeholder with a broken-image symbol, a reason, and the filename.
Empty or unreadable directories also report a reason. Window controls stay
available, and you can navigate past failed entries in a directory or selection.

When a supported JPEG or PNG exceeds the memory budget or texture size limit,
PureViewer can display a reduced image. File Info labels the result and shows
its displayed and original dimensions. The reduced image is the final result
for that open.

## About PureViewer

Open **About PureViewer** from the context menu to see the version, license,
and credits. In the gallery, you can open it from a thumbnail or a gap.
Click the email address to copy it. Use the links to open the project,
contributor list, issue form, or license in your browser. Scroll in a short
window. Choose **Close**, press Escape, or click outside the dialog to
return to the same view.

Development builds show the commit in parentheses, for example
`0.14.0 (8d9243d)`. Click the short ID to open that commit on GitHub.
Unpublished local commits may be unavailable there. The ID identifies the
checked-out commit and does not indicate local edits. Releases and builds
without revision information show only the package version.

## File information

Press `i` or choose **Options → Show File Info** from the gallery or image
context menu. At the top left, **2 of 3** means you’re viewing the second image
in the current order or gallery search results. Repeated paths count
separately. If a rename takes the open image out of the results, the
position disappears until you return to a match.

In both views, `i` also hides and restores **Snapshot** and the progress
of folder checks and changes of order. Work continues while hidden.
Discovery counts, retry warnings and command confirmations remain
available independently.

A panel at the bottom-left of the window shows the current image's
absolute path, pixel dimensions, file size, and format when available.
It stays at the same window corner when you zoom, pan, rotate, or go
fullscreen. Click the path to copy its complete text, including when
a narrow window abbreviates the directories. Hover to see the full path.
**Path copied** appears briefly at the top of the window, including when
you copy from the path-only panel on an error placeholder. Clipboard
copy requires a UTF-8 path.

When available, **Modified** shows the filesystem modification time used by
**Newest first** and **Oldest first**. It appears in every sort order in
your local time zone, down to the second (for example, **Modified
2026-04-18 17:42:09**). This also applies to playing and paused videos.
The file time can differ from when you took the photo or recorded the video.

![File Info showing the path, dimensions, size, PNG format and modification time](../assets/File-info.png)

If an image fails to open, the panel shows only its requested absolute
path, even for a missing file. Press `i` on the error placeholder to
toggle the same saved preference.

The panel is off by default. PureViewer saves its visibility as
`show_file_info` in the preferences file. Tabs, search, File Info and other
text share the same [font fallback](technical-notes.md#text-rendering).

## Preferences

Right-click in the gallery, image view or empty window and choose
**Settings…**. The default shortcut is Command+, on macOS and Ctrl+, on Linux.
Choose a category in the sidebar or, in compact windows, from the list
beside **Settings**. Use Tab and Shift+Tab to move between controls and
Space to toggle a focused switch.
Changes stay in the dialog while you switch categories. When the sidebar
is visible, the footer shows the number of edited settings. If **Check
Loading** appears, correct the values in **Loading** before saving.
If the window is too small for Settings, enlarge it to continue editing
or press Escape to cancel.

![The Loading page in Settings with controls for nearby images and the image memory budget](../assets/Settings.png)

- **Experimental → Skip automatic folder rescans** is off by default on
  macOS. Try it if a network folder requests a full rescan on every save.
  Live Updates still handles files macOS reports by name. When macOS
  reports only the folder, changes may be missed until **Refresh (F5)**.
  Save applies the choice to open and future tabs, including local folders.
  Other windows pick it up on focus. The choice persists across restarts
  and leaves Live Updates, Refresh and Hard Refresh available as usual.
- **Experimental → Video playback** enables [video browsing](#experimental-video-playback)
  on the next launch in supported builds.
- **Shortcuts** lets you [customize keyboard shortcuts](#customize-keyboard-shortcuts).
- **Appearance → Theme** controls menus,
  dialogs, tabs and overlays. The default, **Auto**, follows the system
  at launch and as it changes. On Wayland, this uses the
  [desktop portal](install.md#build-from-source). Auto uses **Dark** until
  the desktop reports a preference.
  Choose **Dark** or **Light** to keep one appearance. Images, thumbnails
  and the [image background](#change-the-background) stay unchanged.
  Native file dialogs follow the platform.

  To switch immediately, right-click an empty tab, the gallery or an image.
  Open **Options** and choose **Auto**, **Dark** or **Light** under
  **Appearance**. The checkmark shows the saved choice, even when **Auto**
  follows a light or dark desktop. This updates the same preference as Settings.
- **Loading → Load nearby images** can speed up navigation by reading images
  ahead of time. This uses memory and can increase traffic on network drives.
  Set **Forward** to 2 and **Backward** to 1 to request the next two images
  and the previous one. The strip illustrates up to three on each side.
  **Reset to 0** switches both directions off without changing the budget.
- **Loading → Image memory (MiB)** sets the budget for the next process
  launch. Windows in the same process share it. Separate launches have
  independent budgets. Quit and reopen PureViewer to apply a change.
- **Loading → Load restored tabs on selection** controls when [restored tabs](#restore-previous-tabs) open their files.
- **Gallery** sets the preferred [thumbnail size, spacing and animated previews](#thumbnail-gallery).
- **Folders** sets the [sort order](#sort-a-collection) for the next single
  folder. Your current collection keeps its order. An explicit `--sort`
  still takes priority.
- **Window → Show rounded window frame** is on by default. See the
  [thumbnail gallery](#thumbnail-gallery) for its controls.
- **Window → Show shadow in image view** (macOS) is on by default and
  works independently of the rounded frame. The window casts a shadow on
  **Black**, **White**, **Checkerboard** and **Custom Color**, even for a
  PNG with transparent pixels. Select [**Transparent**](#change-the-background)
  or enter fullscreen to hide the shadow.
- **Window → Restore previous tabs** enables [recovery](#restore-previous-tabs).
- **Window → Tab dots** controls the [collection tab strip](#collection-tabs).
  **Gallery and empty tabs** is the default. Choose **Always** to keep
  the strip in image view too, or **Auto-hide** to hide it in all views
  until you approach the left edge.
- **Window → Open images at** applies to new windows after **Save**.
  **Gallery size** opens immediately at the same size as a new gallery.
  **Fit window to image** uses the first image’s dimensions and requests
  at least 480 × 280 logical points when the display allows. You can
  resize the window smaller afterward. Both options leave zoom at
  **Fit to Window**. Press `1` to see actual pixels.

**Fit window to image** waits up to 150 ms for the image dimensions. If the file is slow to open or the dimensions are unavailable, PureViewer opens at gallery size instead. The window keeps that size when the image appears. This applies only to this window. Your saved preference stays unchanged.

Choose **Save** to apply appearance, nearby counts, thumbnail size and spacing,
gallery styling, shortcuts and tab dots to this window. Other windows pick them up on focus.
**Cancel**, × or Escape discards unsaved edits. Escape closes an open choice list first. Clicking
outside leaves unsaved edits open. If saving fails, the dialog keeps your
edits so you can retry.

### Customize keyboard shortcuts

The keys in this guide are the defaults. In **Settings → Shortcuts**, search
by action, key or context (**Image view**, **Gallery**, **Both views** or **Video**).

Turn on **Experimental → Video playback** to show **Video** in supported
builds. You can change video keys before saving. For example, replace
Space with K for **Play/Pause**. GIF controls stay the same and Command+K
or Ctrl+K still opens Quick Search. If a video key conflicts with an image
or shared action, change or remove one assignment before saving. Gallery
actions can reuse video keys. Turning playback off hides and preserves your
video shortcuts, even when you restore defaults for the other actions.

- Select **+** beside **Next Image**, press N and choose **Add**. Right and
  Enter still advance, and Left still goes back.
- Select an existing key and press another combination to **Replace** it.
  Choose **Remove** to drop it. An action can have no keys.
- Press Escape to cancel capture. Use Tab or Shift+Tab to move between
  dialog buttons. Ctrl+Tab and Ctrl+Shift+Tab can be recorded.
  **Restore defaults** (**Reset** in narrow windows) resets all shortcut
  rows, including those hidden by a filter.

If a punctuation key shows the wrong symbol, select it, press the same
combination on your current keyboard and choose **Replace**, then **Save**.
For a punctuation key pressed alone or with Shift, PureViewer remembers
a different symbol only when the keyboard layout reports a single ASCII
punctuation character during capture. Older shortcuts keep their original
labels until you record them again.

A key can open the highlighted thumbnail in the gallery and advance in
image view. Actions in **Both views** need a free key in each view.
Remove a conflicting assignment before reusing its key.
Window controls, GIF playback, thumbnail size and text editing
commands keep their reserved keys.
Some combinations go directly to the desktop and never reach the viewer.
**Open Folder** is the quick shortcut for opening a folder at the default
depth. The menu still offers folder options.

Choose **Save** to apply your changes. Menu hints show one active binding.
Other windows update on focus, and your choices persist across launches.
If another window saved different shortcut edits first, reopen Settings
and review the latest assignments. You can always open Settings from the
context menu, even if you remove its shortcut.

### Preferences file

To edit the UTF-8 `preferences.toml` file directly, close PureViewer first.
Create the parent directory if needed.

| Platform | Path |
| --- | --- |
| Linux | `$XDG_CONFIG_HOME/pureviewer/preferences.toml` if `XDG_CONFIG_HOME` is absolute, otherwise `~/.config/pureviewer/preferences.toml` |
| macOS | `~/Library/Application Support/PureViewer/preferences.toml` |

```toml
appearance = "auto"
video_playback = false
limit_video_resolution = true
memory_budget_mib = 512
prefetch_backward = 0
prefetch_forward = 0
load_restored_tabs_on_selection = true
tab_dots = "gallery-and-empty"
```

The other `appearance` choices are `"dark"` and `"light"`.
The other `tab_dots` choices are `"always"` and `"auto-hide"`.

Set the memory budget to a positive integer in MiB. The default is
512 MiB. The prefetch counts are independently configurable nonnegative
integers with a default of zero. Prefetch decodes nearby images in directory or selection
navigation order, including wraparound. PureViewer may keep fewer than
requested under memory pressure. Single-image mode always loads on demand.

PureViewer reads the file at launch. Invalid preferences cause a terminal
error and restore the defaults for that launch. Shortcut entries in otherwise
valid TOML are an exception. A malformed entry uses that action’s default
keys. A reserved key or conflicting assignment restores all default
shortcuts for that launch. Other preferences still apply. Correct the
[shortcut entries](technical-notes.md#shortcut-preferences) before retrying
a blocked save. See [image memory and texture
limits](technical-notes.md#image-memory-and-texture-limits) for what the
budget covers.

## Change the background

Right-click the current image and choose **Background**. With the keyboard,
highlight **Background** and press Right or Enter to open its submenu.
Left or Escape returns to the main menu. A checkmark shows the current choice.
Select **Black**,
**White**, **Checkerboard**, **Transparent**, or **Custom Color…**.
For a custom color, use the color picker or enter a hex value such as
`#2659BE` and choose **Apply**. Drag the **Custom Color** title to move
the panel. Clicking outside or switching windows keeps your draft open.
Choose **Cancel** or press Escape to discard it.

In the eyedropper prototype, **Pick** starts the desktop color sampler.
Click a pixel in the viewer or another app to update the swatch and hex
field. For backgrounds, the viewer previews the sampled color until you
apply it or cancel the edit. Press Escape while picking to keep the draft.
You can still enter a color manually if the desktop declines or cannot
start the request.
Picking leaves the clipboard unchanged.

![The Background submenu showing Black, White, Checkerboard, Transparent, and Custom Color](../assets/Background.png)

_Choose a background from the image context menu._

The background fills the margins and shows through transparent pixels.
Switching backgrounds preserves the image, zoom, and pan. The empty
prompt, loading screen and error placeholder follow [Appearance](#preferences).
By default, viewer windows reload the saved background when they regain focus. See
[transparency limits](technical-notes.md#window-transparency).

### Keep a background in one window

Use `--background` once with `black`, `white`, `checkerboard`, `transparent`,
or a six-digit hex color. Quote the color so the shell passes the `#`
through. You can also start with an empty window and open an image later.

```sh
pureviewer --background transparent reference.png
pureviewer --background '#2659BE' photos/
printf '%s\n' a.png b.png | pureviewer --background checkerboard -
pureviewer --background white
```

In this window, **Background (This Window)** changes the background for
all tabs. The choice stays in effect when you switch views, refresh, open
another collection, or return to the window. Neither the choice nor the
last custom color is saved. Other preferences still work as usual.
New Finder windows and launches without `--background` use the saved
background.

### Background preferences

The preferences file also accepts these defaults.

```toml
background = "black"
background_color = "#000000"
```

Valid background names are `black`, `white`, `checkerboard`, `transparent`,
and `custom`. Use a `#RRGGBB` value for `background_color`. The last custom
color stays available when switching modes.

## Keep a reference visible

Right-click the image or gallery and open **Options**. Choose **Always on Top**
or **Pin Across Workspaces** for this window. A checkmark shows when it’s on.
You can also press **Shift+T** while the window has focus.
Use either control again to turn it off, even after changing folders or
opening a broken image. PureViewer does not save this choice.

- **Always on Top** on macOS keeps a window above ordinary windows on its
  Space. Each new window starts with this off. Entering fullscreen clears
  the choice. You can turn it back on after leaving fullscreen.
- **Pin Across Workspaces** on Hyprland 0.57.2 keeps a floating window
  visible across workspaces on its monitor. Float the window yourself
  first. Stay on the intended workspace until the change completes as
  pinning and unpinning can move the window to the active workspace.
  Reopen the menu to check the result. Unpin before tiling again.
  Hyprland controls what happens to a pin during fullscreen.
- Other Wayland compositors have no such menu action. Use your compositor's
  own window controls where available.

See [platform limits](technical-notes.md#window-ordering-and-pinning).
