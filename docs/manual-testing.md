# Manual testing

Run the sections affected by the change on macOS and Gentoo with native
Wayland. Use a floating window for movement checks and also try tiled
resizing on Wayland. Run `cargo fmt --check`,
`cargo clippy --locked --all-targets -- -D warnings`, and `cargo test --locked`
from the repository root before desktop checks.

Start testing a trusted, non-draft PR as soon as the local checks pass for
its exact head commit. Record the SHA and local results in the PR and add
`needs-testing`. GitHub Actions can run in parallel. Record pending and failed
jobs in the PR against the tested SHA. Investigate failures promptly and
pause any affected scenario. Retest affected behavior on a new head and obtain fresh owner
approval. A manual pass cannot replace successful CI before merge.

Record the tested Git SHA, OS, compositor and version, display scale,
input method (physical or simulated), and each pass, failure, or pending
check in the relevant issue or pull request. Use the
[v0.1.0 verification issue](https://github.com/4ndrs/pureviewer/issues/12)
for release-candidate results.

For repeatable image-only timing checks, see the
[local performance workload](performance.md).

## Empty window and picker

On macOS and Gentoo/Wayland, run `cargo run` without a path. Use a fresh
empty window for each selection.

1. Resize the window. Check that **Open File** and **Open Folder** remain
   distinct below the drop hint and above any recent images. Drag the empty
   space around them to move a floating window.
2. Click **Open File**, then try Command+O on macOS or Ctrl+O on Linux.
   Click **Open Folder** and check that **Max depth** starts at 1 and
   **Include hidden files and folders** is off. Press Enter and check
   that the native folder picker opens. Cancel it, then use
   Command+Shift+O on macOS or Ctrl+Shift+O on Linux. Check on each
   platform that the shortcut opens the native picker immediately.
   Leave each picker open for ten seconds. Check desktop responsiveness
   and cancel to return to the prompt.
3. In **Open File**, enter a folder and select an image. Confirm it opens
   in the same window and Right does not advance to its neighbor.
4. Choose a directory with numbered images and a nested folder through
   the **Open Folder** button using the default options, then through the
   shortcut. Compare with dropping that directory. All three should
   show the same direct images in the gallery using the saved sort
   preference. Repeat with empty and unreadable folders where permitted.
5. At normal and Retina scale, resize to a narrow or short window. Check
   that both labels stay on one line and the two buttons have matching
   heights. In Auto, Light and Dark, hover and Tab through the opening
   buttons, including **Saved galleries…** and **Restore previous tabs**
   when present. Check that all four stay gray, change shade on hover
   and darken on press. Park the pointer over one button and Tab to
   another. Only the focused button should have an outline and respond
   to Enter.
   All four buttons should match in height, with similar padding around
   their icons and labels. With and without **Recent images**, check that
   there is space below **Saved galleries…** after scrolling to the bottom.
   Tab to **Open Folder** and press Enter. Check that depth and hidden
   options appear together. Repeat from the gallery and image view with
   **Open → Open Folder…** and **Open → Add Folders…**.
   Try a tree with one image at each of five levels. At **Max depth** 1,
   2 and 3, expect one, two and three images. Select the number and
   check that it stays legible against the highlight. Type 4, try − and
   +, then switch to **All subfolders** and back to **Max depth**. The
   number should stay centered between the buttons and keep its value.
   Depth 4 should show four images and **All subfolders** should show
   five. Check that **Choose Folder…** is blue and changes shade on
   hover, while **Cancel** and the stepper buttons stay neutral.
   Try a blank value and 0 in **Max depth**. **Choose Folder…** should
   be disabled with a legible label. Confirm that depth 1 is valid.
   Tab and Shift+Tab through the controls and toggle **Include hidden
   files and folders** with Space and by pointer. Check that focus stays
   visible in compact windows and both themes, and that **Cancel** and
   Escape close the dialog.
6. Try a slow mounted folder. Check that the viewer stays responsive.
   Where the desktop permits a file drop during selection, confirm a late
   picker result cannot replace the dropped image. Check that dropping a
   file still opens just that image and lowercase `q` quits an empty window.

## Editing paths in macOS pickers

1. Copy a synthetic folder path. In **Open File**, press Command+Shift+G
   and then Command+V. Expect the path once, with no beep. Try Command+A,
   Command+C, Command+X and Command+V to select, copy, cut and restore it.
2. Cancel, reopen and use **Edit → Paste**. Navigate to the folder and
   open a file. Repeat with the native folder picker in a second window
   opened through Finder. Check that cancellation preserves the collection,
   only the initiating window changes on success and **Edit** appears once.
3. In gallery search, paste, select all, copy and cut a query. Check
   that only the query changes. Leave search and use **Copy Image** on
   a thumbnail. Verify the image pastes into an image editor. Check that
   the application menu still offers Hide and Quit and both shortcuts work.

## Detached folder options on macOS

From an empty window, open **Open Folder** and click **Choose Folder…**.
The options window should disappear before the native picker opens.
Cancel the picker. Check that the prompt responds and the options window
stays closed. Reopen, select **All subfolders**, Tab to **Choose Folder…**
and press Enter. Choose a folder. Check that the gallery includes its
nested images.

Repeat from the gallery with **Open Folder** and **Add Folders**. After
Cancel the same thumbnail should be selected. After confirmation only the
initiating window should change. Check that no frozen options window
reappears in either case. Repeat in a second viewer opened from Finder.

## Tabs during native file and folder selection

With two tabs open, try both **Open File** and **Open Folder**. If the
desktop lets you focus the viewer again, try clicking another tab, F6,
Ctrl+Tab, Ctrl+Shift+Tab and the new and close tab shortcuts. Check that
the active tab and tab count stay unchanged. Another viewer window should
still accept tab commands. Cancel, then repeat and select a path. Check
that the selection opens in the original tab and that tab commands work
again after either outcome.

On Wayland, compare tiled and floating viewers. Try the empty window,
gallery and image view, including **Add Files…** and **Add Folders…**.
Check light and dark themes with File Info off and on.

1. Open a picker. Expect no hint during folder options, initial opening
   or normal selection and cancellation.
2. With the picker still open, focus its viewer. Only that viewer should
   briefly suggest using the window switcher to return to the correct
   picker. Check that the hint expires while you stay in the viewer and
   leaves File Info and error messages readable.
3. Use the desktop window switcher or move the floating viewer aside
   and focus the picker. The hint should clear. Repeat the focus change,
   then press Escape in the picker or finish selecting. Check that no
   hint remains and no second picker opens.

Record whether the picker stays above its parent when focus changes and
whether unrelated applications can cover it. On Wayland, record only
whether the portal received a nonempty parent identifier. Omit identifier
values and paths. If present, check whether the portal backend associated
the dialog with the parent before attributing stacking to the compositor.
Record any step you cannot observe as unverified.

## Hidden images and folders

1. Prepare two synthetic folders, each with a visible image, a hidden
   image named `.photo.png`, a PNG named `.entry`, a plain text file
   named `.other`, and an image at `.cache/.nested.png`.
2. Use **Open Folder** from the empty window or **Open → Open Folder…**
   from a loaded view. Turn on **Include hidden files and folders** at
   **Max depth** 1. Select both folders and expect six images. Repeat
   with **Max depth** 2 and **All subfolders**. Expect eight each time.
   Compare with `pview -g --include-hidden --max-depth 2 A B`.
3. Rename a hidden image to a visible name and back. Verify one occurrence
   after each change. Add an extensionless PNG under `.cache` and check
   live updates where available, then Refresh and Hard Refresh. Verify
   the same images after reopening a saved gallery and restoring tabs.
4. Cancel the options dialog or picker and reopen it. The switch should
   start off. Select both folders with the direct picker shortcut and
   check that only the two visible images appear. Try a large synthetic
   hidden tree and switch collections while it opens. Check that the replacement stays free of late arrivals.

## Replace a collection

1. Zoom an image. Right-click and check **Open** is first, even in a short
   window. Choose **Open → Open Folder…** and cancel with Escape. Check
   the same image and zoom. Repeat from a scrolled, filtered
   gallery with **Open → Open File**. Check the query, highlight and scroll.
2. Try both shortcuts from [the empty window checks](#empty-window-and-picker)
   in each view. Holding a shortcut should open one native picker. On
   macOS, check that Command+Shift+O opens the native picker directly.
   Then choose **File → Open Folder…** and check that the options open.
   On Linux, check that Ctrl+Shift+O opens the native picker directly.
   Check that typing in search or navigating a menu keeps shortcuts
   from opening a picker.
   Compare the result of each picker with dropping the same path.
3. Try a slow folder, navigate as images arrive, then open a different
   collection. Check that late images stay out. From an empty or unreadable
   folder’s error message, use **Open** to recover.
4. On macOS open another viewer through Finder. Check that its dialog and
   selection belong to that window. Where possible, close the window with
   a pending picker and check that other viewers remain unchanged.
5. Check that each context menu's **Open** submenu offers exactly one
   **Open Folder…** command. On macOS, check the **File** menu in the
   empty window, gallery and image view. It should offer exactly one
   **Open Folder…** command. Check that choosing the command opens
   the default options in each view and that the menus omit the direct
   picker shortcut. From a filtered gallery, cancel the folder options
   and native picker separately. Verify the query, highlight and scroll.
   Repeat from a zoomed image and verify the
   zoom. Choose **All subfolders**, then select a folder with nested
   images and compare with `pview -r FOLDER` using the same saved sort
   order. Reopen with the direct picker shortcut and check that only
   direct images remain.
6. Repeat the recursive choice with an empty tree, an unreadable folder
   where permitted, and a large tree. Compare errors and progress with
   `pview -r`. Try a drop or close while the picker is pending. Check for
   stale results and verify [recursive refresh](#refresh-recursive-folders)
   behavior, including the warning when coverage is partial.
7. Close a second tab, then open a file picker from the first tab’s gallery.
   If the desktop lets you refocus the viewer, check that **Open → Reopen
   Closed Tab** is disabled and the shortcut leaves the gallery in place.
   Accept a file and verify that it opens in the first tab. Reopen the
   closed tab and check its contents. Repeat with cancellation and with
   the folder picker. Cancellation should leave the gallery unchanged.
   Check both native and embedded context menus where available.

## Remember picker locations

Use a fresh profile on macOS and Linux. Record the portal backend and
whether the native dialog honors each starting folder. The platform may
keep its own history even after PureViewer clears both paths.

1. In **Settings → Folders**, check that **Remember picker locations**
   starts off. Enable it and save. Use the empty prompt to open a file
   in A, then **Open Folder** with **All subfolders** to open folder B.
2. Restart and try both shortcuts. Expect A for files and B for folders.
   Navigate elsewhere and cancel, then drop a file from C. The next
   suggestions should still be A and B. Try multiple folders and compare
   the next suggestion with the first folder in the returned selection.
3. Rename B or disconnect a test share. Check that the viewer responds
   while opening the folder dialog and the platform default is usable.
4. Choose **Clear both locations**, then **Cancel**. Check that A remains.
   Repeat with **Save**. Both stored paths should disappear and the
   switch should stay on. If a picker in another window was open
   during the clear, accepting its result should leave both paths empty.
   Make new selections, turn the feature off
   and save. Check that neither stored path returns on restart.

## Multiple selections in Open dialogs

Repeat on macOS and Linux. Record the Linux portal backend or Zenity
fallback and any restrictions on selecting more than one folder.

1. Keep a second tab open with a highlighted image. From an empty tab,
   choose several files with **Open File**. Check image view, navigation
   through only those files and wraparound. Repeat from a loaded gallery
   using the shortcut and **Open** submenu. Cancel once in each view.
2. Select two folders with direct and nested images. Check one shallow
   gallery grouped by folder. Repeat with **Max depth** 2 and
   **All subfolders**. Check the same cutoff in both trees.
3. Add an eligible image to each root. Check arrivals and **Refresh**.
   Switch back to the second tab and check the original highlight.
   Where a drop is possible while choosing, drop an image and then
   confirm several paths. The dropped image should remain open.

## Add to the current tab

Repeat on macOS and native Wayland with a disposable profile and scratch
folders. On macOS, try the **File** menu as well as both context menus.
See [Add to the current tab](usage.md#add-to-the-current-tab).

1. Open a file in image view, zoom in, and use **Add Files…** to select
   the current file and two new ones. Check that the view stays on the
   current image and both new images follow it in **Original** order.
   Cancel a second picker and check that the collection stays as it was.
2. Open a folder and the same explicit image path twice in one selection.
   Keep another collection in a separate tab. Name and color the first
   tab, sort by **Name**, search for a shared part of the filenames and
   highlight the later repeat. Use **Add Folders…** in the gallery to
   select overlapping roots with **Max depth** 2 and **Include hidden
   files and folders** on. Add another folder with **Max depth** 1 and
   hidden items excluded. Check that the repeats and highlight remain,
   each new path appears once in the sorted results, and each batch uses
   its own depth and hidden-file settings. Check the tab name and color,
   search and other tab.
3. Pause Live Updates before adding a folder. Save a new eligible image
   there after the addition finishes. Check that it appears after
   **Refresh** and that Live Updates stays paused. On a test share, try
   an unavailable addition and check that existing images remain
   browsable. Restore access and refresh. Where the picker allows
   switching tabs or dropping onto the viewer, try each before accepting
   an addition and verify the late reply leaves the new tab or
   replacement collection intact.
4. Save the tabs before an addition. Check that reopening that named
   save keeps its earlier contents. Use **Update from this window…** in
   the window with the addition, then reopen the updated save. Repeat
   with **Save all tabs…** under a new name and with [tab recovery](#restore-previous-tabs).
   Check the added inputs, their folder settings and the original repeats.
5. Check that a piped list cannot use either Add command. Use ordinary
   **Open File**, **Open Folder** and a file drop in a populated tab and
   check that each still replaces its collection.

## Collection tabs

Use the [tab shortcuts](usage.md#collection-tabs) on macOS and native
Wayland. Check both a floating window and a tiled window where available.

1. Open a gallery with repeated paths. Sort, filter, leave the editor
   with Down and scroll to a later occurrence. Open two new tabs. In one,
   drop an image, rotate it, zoom and pan. In the other, choose a recent
   image or use **Open Folder**. Cycle both ways past each end. Check
   the same views, highlight, search and position with no window resize.
2. Keep a search field focused and try the shortcuts. They should leave
   the tab in place. On Linux Ctrl+W can delete a word. Repeat with
   Settings open. Switch during a slow open, drop a replacement or close
   the tab. Check that later results stay out of the active collection.
3. Switch away from a recursive folder. Add and remove files within and
   beyond its depth limit. Return and check the saved grid appears before
   it catches up. Verify a later save appears under live coverage, and
   try F5 in a Snapshot folder. Cycle rapidly while a folder is slow.
   Cycle through eight quiet, watched folders twice. Expect no Refresh
   progress. Open the same folder in two tabs, switch to a third tab,
   then add and remove images in that folder. Return to each copy and
   check both update. Close one copy and verify the other still updates.
   If a network save produces no notification, use F5 to pick it up.
4. Switch away from a [paused pipeline](#progressive-stdin-selections),
   resume the producer and check all paths arrive in order. Leave an
   animation, then return and check that playback starts over.
5. Check pinning stays with the window. Close individual tabs and then
   the last one. Try lowercase `q` with several tabs and confirm it closes
   that window. On macOS check Finder opens a separate window and
   Command+Q quits all windows. Relaunch and check tabs are gone.
6. Check the default strip appears in the gallery and empty tabs and
   hides in image view. Expand the list and switch between a gallery and
   an image tab. Pause over each name after clicking. Check the list edges,
   dots, names, counts, preview slots, **…** and **+ New tab** stay in
   place throughout. Repeat in a compact window and click a dot while
   the strip is still opening. Check the animation finishes smoothly.
   Choose **Settings → Window → Tab dots → Auto-hide**
   and save. Approach the left edge from a corner in all three views. Move diagonally into the list. Check the slide and fade,
   colored rings, filled active dot, names and image counts. No thumbnail
   should move. Leave the list and check it disappears completely. Repeat
   with Reduce Motion on macOS and check the transition is immediate.
7. Pan a zoomed image and drag a file across the edge. The list should
   stay hidden. Check that clicking and scrolling over a visible list
   leaves the gallery, image zoom, search and empty-window buttons alone.
   After dismissal click a thumbnail where the list was.
8. Add enough tabs to overflow a short window. Scroll the list, switch
   with the keyboard and check **+ New tab** stays visible. Use F6, Home
   and F2 to rename an inactive tab, choose a color and save. Give two
   tabs the same color and check the active one stays distinct. Try a
   long name in a narrow window. Cancel an edit with Escape and press
   Escape again to dismiss the list before leaving the underlying view.
   Close an inactive tab from **…** and check the active view stays put.

9. Browse landscape and portrait thumbnails, then open a fresh tab. Check
   that the previous row keeps up to three centered square crops and the
   empty row stays blank. On standard and high-density displays check
   fine details and diagonal edges, and confirm the previews
   leave room for names, counts and the edit button.
   Click a crop to switch. Replace the collection
   and check that its old crops disappear. Shrink the window until the
   strip hides and confirm the name and edit button remain usable.
10. Repeat with 40 tabs and a low image memory limit. Scroll and reopen
    the list over a slow collection. Check for responsive input and no
    additional file activity on hover. Missing crops are expected.
    Change a pictured file and check that its old crop disappears after
    the viewer processes the change.
11. In **Settings → Window → Tab dots**, choose **Always** and cancel.
    Check the list still hides completely. Repeat with **Save**.
    Check the dots appear in all views here, in another window when
    focused and after relaunch. Restore **Gallery and empty tabs** and
    check image view returns to auto-hide. Choose **Always** again.
12. With dots enabled, repeat steps 7–10. Hover over the dots to reveal
    names and rounded previews. Check the strip expands in place
    and that the dots and **+** stay aligned with their click targets.
    Move away, then return midway through collapse. Check the filled
    dot stays visible in a short window and the colors remain legible on
    light and dark images. Confirm the image and gallery keep their size
    and position. Pan and drag across the dots, then open Settings and the
    context menu. The list should stay collapsed throughout. On macOS,
    right-click a thumbnail and choose **Settings…**. Change a setting,
    save, then hover over the dots without clicking the viewer. Check that
    the list expands. Repeat with Cancel, the red close button and Escape.
    Also dismiss the context menu without choosing an item and try hovering.
    With many tabs, toggle File Info. Check the dots and **+** stay centered both
    at rest and when expanded. Check the strip leaves room for the gallery
    count, folder status and image path, including wrapped paths. Turn
    File Info off and open and dismiss search in a narrow gallery. Check
    the dots clear the moving search bar. Shrink the window until only the
    active dot fits, then until no dots fit. Hovering over the search field
    should leave it open and F6 should still open the list.
    In an empty tab check the drop
    hint, Open File button and Recent images heading remain readable.
13. Let two galleries finish loading at the same window and thumbnail size.
    Alternate with Ctrl+Tab. Check that unchanged thumbnails return quickly
    after a brief file check. Replace one visible image while its tab is
    inactive. Return and check for the new pixels, then use Hard Refresh
    and check that the visible page reloads. Repeat with many tabs and a
    low memory limit. Older pages may reload. Verify scrolling and opening
    a large image still work after closing an inactive tab.

### Edit a collection tab

1. In Light and Dark, use F6 and F2 on an inactive tab. Change the
   selected name and use Tab and Space to pick a different color. Try
   Cancel and Escape separately. Try closing a dirty editor and choosing
   Keep Editing. Only Save or Enter with a nonblank name commits the change.
2. Open **…** on an inactive tab. Check Edit, Manage and Close target
   that row without changing the active collection. Repeat by right-click.
   Keep the menu open near the window edge. Check that the floating tab
   list stays visible, then cancel with Escape.
3. In Edit Tab and in Tab Manager, choose the multicolor circle. Cancel
   a custom color, then apply a hex value. Cancel the edit and check the
   tab kept its original color. Repeat with Save. Reopen the picker and
   check the hex value and that the viewer background stayed unchanged.

### Tab Manager

1. Open two windows with several tabs. Use Command+Shift+K on macOS or
   Ctrl+Shift+K on Wayland. Verify the manager follows its owner and the
   second window remains usable. Check the Mac File menu, title area,
   dragging, focus return and Linux close and resize controls.
2. Search, inspect an inactive tab, then edit and cancel. Check the filter,
   row, list position and active collection. Clear search and drag a row.
   Check switching, closing and reordering after narrowing and widening.
3. Save all tabs. Select a saved gallery and try Rename, Update and Delete.
   Back out before confirming each. Check the replacement names, colors,
   counts, path hints and skipped tabs, then confirm one update and reopen.
   Check Quick search still works with Command+K or Ctrl+K.

### Open tab locations

1. Open a folder named `Fall 2023`, rename its tab, then open a second
   folder with the same name under another parent. Check the parent names,
   Current indicator and complete paths. Include a long mixed-script path,
   an empty tab and an unloaded tab. Inspecting the latter must leave it
   unloaded and show its stored paths without guessing their kind.
2. Select files from several folders including `Fall 2023` last. Open its
   parent recursively in another tab. Search for `fALL 2023` and check
   the highlighted matches in tab order. Inspect the opened folder,
   selected file counts and loaded subfolder with its recursive root.
   Search for a late filename and page through the names. Check that the
   previews, Locations, Contents and Position appear in that order.
3. Rename a match and check the path search remains. Use Up, Down and
   Enter in wide and narrow windows, then Back in the narrow layout.
   Clear search and switch tabs. Check gallery filters and Saved Galleries
   are unchanged. Close the manager, move the last image from one
   subfolder to another and refresh the recursive tab. Reopen the manager
   and check that the new location replaces the old one.
4. Compare two paths ending in the same two folder names. Check the
   distinguishing ancestors, ellipses and full paths on hover. Use the
   **File names** triangle, then press Enter to collapse the names. During
   initial recursive discovery, advance to page two and check that the
   page stays selected when discovery finishes. In a wide
   window, edit a tab directly and discard the draft.

### Reorder collection tabs

1. Give three tabs distinct names and colors. Drag the active row to the
   top, then drag an inactive row past it. Check the grabbed row follows
   the pointer, neighbors move aside and the active collection stays put.
   Verify Ctrl+Tab, Save all tabs and recovery follow the new order.
2. Repeat from a collapsed dot and a preview. Check small movements still
   click, **…** edits, **+** adds and dragging an image out still works.
   Cancel with Escape, release outside the list and switch windows during
   a drag. Check the original order survives each cancellation.
3. Try each Tab dots setting, a narrow window and enough tabs to scroll.
   Hold at either edge to reach the first and last positions. Check search,
   selection, scroll, zoom, pan and folder updates stay with their tabs.
   With reduced motion on, the gap should update without a spring effect.

## Restore previous tabs

Use an isolated preferences directory and disposable images.

1. With recovery off, close a window with several tabs and launch without
   paths. Confirm an empty window. Enable [recovery](usage.md#restore-previous-tabs).
2. Open a recursive gallery and an explicit file selection. Customize a tab,
   sort and filter the gallery, select a later image, and leave an empty
   tab alongside them. Close the window with the gallery active. Add a
   matching image, launch without paths and check the new contents, order,
   search, highlight, active tab, name, color and skipped count.
3. Close the tabs individually. Open a single file, folder or pipe and
   check only that input appears. Repeat with a cold Finder open. Create an
   empty tab, restore, then open another empty tab. Check the original work
   remains and there is no second restore button.
4. Close two eligible windows separately. Confirm the last one reopens.
   On macOS quit several windows together with Command+Q. Expect the most
   recently focused eligible window, even if a single file had focus last.
   Repeat with a known previous record. After Recent finishes saving,
   have another process hold the isolated `.preferences.lock` during quit.
   Check that quit finishes promptly and the old record still reopens
   after releasing the lock.
5. Rename a folder and remove a selected file before reopening. Check
   errors or fallback selection and switch tabs while a share is slow.
6. In both themes restore three folders with the middle tab active. Keep
   a background folder offline. Check for gray dots and **Unloaded** in
   the expanded strip and Tab Manager. Hover, rename and reorder without
   opening the folders. Save all tabs, quit and relaunch. Check that the
   edits remain and the other tabs still show **Unloaded**.
7. Switch by click, Ctrl+Tab and **Switch to Tab**. Check that the first
   visit restores the selection, search, sort and color or reports the
   offline path. Revisit a loaded tab and check it keeps its position.
   Restore again, close an unloaded tab and check it never starts loading.
8. Reconnect the folder. Open the saved gallery and check all tabs load. Turn off **Load restored
   tabs on selection**, save and restore again. Check all tabs load together.
   Disable recovery and save. Check the record is gone and the next
   launch without paths is empty.

## Saved galleries

Use isolated preferences and disposable fixtures. Check the
[controls](usage.md#saved-galleries) on macOS and Gentoo with native
Wayland, including a narrow window and light and dark appearance.

1. Open a recursive gallery in a single tab. Choose **Save all tabs…**
   in Tab Manager and save the entry. Open an explicit file selection in a
   second tab. Name and color the tabs, filter the gallery, select a later
   image and leave a third tab empty. Choose **Save all tabs…** from Quick
   search. Check that the form lists both collections and one skipped tab.
   Try a blank or duplicate name before accepting the suggested name.
2. Open Quick search with the platform shortcut in the gallery and
   image view, then use **Saved galleries…** from an empty tab. Filter
   by saved name, custom tab name and path. Use the arrow keys and Enter
   to select a result. Repeat with Escape from Quick search and the name
   form. Check that focus returns and that the underlying view is intact.
3. Change the fixture folder and open a saved group with a collection
   already open and an empty tab active. Check that the first collection
   uses the empty tab, the rest append in order, and existing work
   remains open. Check the active tab, names, colors, depth, search,
   sort and image selection. Repeat with **Remember current image**
   off and with a missing path. Switch tabs while opening.
   Reopen a large gallery sorted by **Newest** with a remembered image.
   Check that thumbnails appear during discovery and the saved highlight
   returns when available. Repeat and move the highlight while discovery
   is running. It should stay on your choice as more results appear.
4. Open the list in two windows. Rename an entry in one and try
   deleting from the stale list in the other. Check the error and reopen
   the list to see the rename. Cancel and then confirm a deletion.
   Relaunch without paths with recovery off and check the remaining
   entries are available to open from the empty view.
5. Compare Quick search, Save, Rename, Update and Delete with Settings
   in both themes. Check the margins, text and focus ring. Try a long
   name and a search with no matches. In a narrow, short window, scroll
   the results and tab through the forms. Check that the focused control
   stays visible. Hover a different command and check that only the
   keyboard selection stays blue and Enter runs it. With an image open,
   search for `tab` and press Tab until **New tab** receives focus.
   Check that its focus ring is visible and no other result has a blue
   fill. Press Enter and check that a new tab opens.
6. In both themes, check that **Add to this window**, **Save** and
   **Update** are blue with white text. Hover **Rename…**, **Update from
   this window…** and **Cancel** and check they stay gray. **Delete…**
   starts as red text and fills red with white text on hover. On the
   confirmation prompt, **Delete** is solid red and darkens on hover.
   Check that **Cancel** starts focused and its outline stays visible
   on hover. Press Enter without tabbing and check that the gallery
   remains. Reopen the prompt and check Tab moves focus to **Delete**
   and Shift+Tab returns it to **Cancel**.

### Update a saved gallery from this window

1. Save a single reusable tab and create a second saved gallery for
   comparison. Reopen the first save in a new window, make changes to its
   tab and add a folder tab from a separate input. Sort the folder by
   **Name** and make sure several files match any search filter. Add an
   empty tab, then activate the folder tab and highlight an image after
   the first match. In a separate window, check the saved gallery opens
   with its original tabs.
2. Choose **Saved galleries… → … → Update from this window…** on the
   first save. Verify the confirmation shows one saved tab, two proposed
   tabs and one skipped tab, and explains that separately opened tabs
   are included. Try **Cancel** and Escape separately. After each, reopen
   the saved gallery in a separate window to check the original contents.
3. Confirm an update with **Remember current image** on. Check
   that the name is preserved, the comparison save still opens as before
   and the open tabs stay in place. Reopen the updated save in a fresh
   window and check tab order, active tab, names, colors, search, sort,
   folder options and Live Updates. Let discovery finish without navigating
   and check that the folder tab highlights the selected image after the
   first match. From the original update window, repeat the update without
   changing its tabs or selection and turn off **Remember current image**.
   Reopen the save in another fresh window, let discovery finish and check
   that the folder tab highlights the first match.
4. In a window with only an empty tab, check that the update action is
   disabled or confirmation is unavailable, and the saved gallery still opens.
5. In one window open the update confirmation. In another window rename
   the same saved gallery, then try confirming the pending update. Expect
   an error. Reopen the list and verify the rename and original contents
   of that entry are present.
6. In the isolated profile, open a fresh confirmation and temporarily
   remove write permission on the directory containing
   [the saves file](technical-notes.md#saved-galleries-storage).
   Try confirming and expect a write error. Restore write permission and
   reopen the gallery to verify the last successful save is intact.

## Recent images

1. Open a collection with several valid files and a broken file. View two
   valid images and visit the broken one. Open an empty window and check
   that only the viewed images appear, newest first. Click an entry and
   verify that Right leaves the same file displayed.
2. Open two empty windows. Right-click the inactive window without first
   clicking to focus it. Verify the menu opens and closes when you switch
   windows. Right-click again and choose **Options → Clear Recent Images**.
   Both rows should disappear. View an image, then turn off **Remember
   Recent Images** in Options. Check both windows clear. Open more images
   while disabled and verify that turning the option back on starts empty.
3. View a test file over Samba. Disconnect and open an empty window. Use
   the picker and a local file drop while the share is slow or offline.
   Reconnect and launch empty again. The Samba entry should reappear. If
   the file disappears after its thumbnail loads, clicking it should show
   the error placeholder.
4. On macOS, use Finder to open two different images in separate windows.
   Close the first as soon as its image appears. Confirm the second remains
   usable, then quit with Command+Q. Launch empty and check both images appear
   in the recent list.

## Directory and selection navigation and drops

1. Run `cargo run -- tests/images`. Press Enter to open the highlighted
   cell. Browse with Right, Enter and Left, including past `corrupt.png`.
   Verify wraparound at both ends.
   Space, Backspace, and Enter with Shift, Control, Alt/Option, or
   Command held should leave the current image in place.
2. Use a collection with images whose fit and actual sizes differ. Verify
   that it starts fitted. Zoom and pan, then navigate and check that the
   next image is centered and fitted. Press `1`, zoom and pan again, then
   navigate in both directions and wrap at either end. Each image should
   open centered at actual size. Press `0` and navigate again. Each image
   should fill as much of the window as its aspect ratio allows.
3. In a separate window, run `cargo run -- tests/images/red.png`. Check
   that the navigation keys leave the image in place.
4. Prepare a directory containing distinct `blue.png` and `green.png`
   images and a separate yellow PNG named `one image.png`. On Wayland,
   use Thunar if checking its file-manager integration.
5. Drag the directory over the red image and release outside the window.
   The red image should remain visible.
6. Manually zoom and pan the red image. Drop the directory by itself
   and check that the gallery opens with two cells. Press Enter. Either
   image can appear first at the initial zoom and position. Right should
   advance to the other image. Press `1`, drop the yellow PNG alone,
   and verify the new session returns to Fit to Window. Right should leave
   the yellow image in place. Check window size and verify the source
   files are unchanged.
7. Open `tests/images/corrupt.png` and drop the directory onto the error
   placeholder. Confirm browsing works again.
8. In the file manager, select the directory and the yellow PNG and drop
   them together onto the viewer. Check that the old session is replaced,
   the window size stays fixed, zoom and pan reset, and navigation wraps
   through only blue, green and yellow. The file manager decides whether
   yellow comes before or after the two images from the directory.
   Repeat the drop onto a fresh empty window.

9. Open a directory with `pview -r path/to/directory` containing `2/photo.png`
   and `10.png`. Confirm both images are included and a plain launch of
   the same directory opens only its directly contained images. On a slow
   mounted share, drop a local file or close the viewer while recursive
   discovery is pending. Late discovery results should leave the replacement
   image alone.

## Recursive depth limits

1. Prepare distinct images at `favorite.jpg`, `root/10.jpg`,
   `root/album/2.jpg` and `root/album/day/1.jpg`. Run
   `pview --max-depth 0 favorite.jpg root/`. Only the favorite opens in
   image view. With just `root/`, expect the empty-directory explanation.
2. Run `pview --max-depth 1 root/`. The gallery shows only `10.jpg`.
   Repeat with `-rg --sort name --max-depth 2` and expect `2.jpg` before
   `10.jpg`. Plain `-r` includes all three. Run
   `pview --max-depth 1 root/ root/album/ root/` and navigate in image
   view through `10.jpg`, `2.jpg`, then the second `10.jpg`.
3. On a synthetic share with directory-list logging, delay listing
   `day/`. Limits 0, 1 and 2 should list respectively no folders, only
   `root/`, and both `root/` and `album/`. Metadata lookups can still
   occur. At 3, confirm the delayed listing starts. Use
   `pview -g --sort name --max-depth 3 favorite.jpg favorite.jpg root/`.
   Select the second favorite during the delay. Release the listing and
   check final order and highlight. Return to Original and confirm the
   second favorite stays selected without a new listing.
4. Repeat the delay and drop a different file, then repeat and close the
   window. After releasing the listing, check for no further traversal
   or late changes to the replacement image.

## Progressive stdin selections

1. Run `{ printf '%s\n' '/path/to/first.png'; sleep 10; printf '%s\n' '/path/to/second.png'; } | pview -` with two distinct test files. The first appears during the pause. Zoom or pan before the second arrives and verify the view stays put. Press Right after the second arrives and verify the second image appears.
2. Repeat the paused pipeline and drop a different image before the second path arrives. Verify the drop opens a single image and late input leaves it unchanged. Repeat and close during the pause. The viewer should close immediately even if the shell still waits for the producer.
3. Run `find /path/to/fixtures -type f -name '*.png' -print0 | pview -0 -` on a directory that includes a PNG with a newline in its filename. Check that the entire name opens as one image and no spurious entries appear.

## Collection order

1. Open a recursive tree with `pview -rg --sort original path/to/tree`.
   Use a slow mounted subtree after an early local image where available.
   Verify the early image is usable while later results arrive. Repeat with
   one large, shallow folder on a slow share. Scroll, select a later image
   and check that the view stays put as new paths arrive. Note the sequence,
   switch to Name and restore Original. Check that the same occurrence stays
   selected and the sequence matches this launch.
2. Repeat with `--sort name` and check that all filenames are ordered
   together, including `photo2` before `photo10`. Use matching names in
   different folders to check source order for ties.
3. Pass several folders, duplicate files and a missing path. Compare
   `--sort newest` with `--sort oldest`. Check the first and last
   modification times, tied entries and the missing path at the end in
   both directions. Check that failed images remain navigable.
4. Run the paused pipeline with `pview -g --sort newest -`, using a
   newer file for the second path. Add another pause after the second
   path. Check that the first thumbnail appears during the first pause
   and that the newer file moves to the top with the outline during the
   second. Repeat with **Name** and **Oldest first**, using a second
   path that sorts ahead of the first for each method. Repeat with
   `pview --sort newest -` and `pview -g --sort shuffle -`. Both
   should wait until EOF, and the Newest first image view should open
   the newer file. Check that a replacement drop and quit work during
   the pause.
5. Launch with `--sort shuffle`, note a complete pass, wrap and step
   backwards and forwards. Confirm the same sequence and one visit per
   occurrence. Check the same order in the gallery.
6. Set `directory_sort = "newest"` in an isolated preferences file.
   Confirm that one directory follows the preference and `--sort original`
   overrides it once. Multiple paths and stdin should keep source order.
7. In a gallery with repeated paths, highlight the second occurrence.
   Right-click and choose **Sort by → Shuffle**. It should move to the
   first cell. Move to a different cell, then choose **Reshuffle** and
   check that this occurrence moves to the start. Choose **Original order**
   and check its source position. Confirm the menu clicks leave the gallery
   open. Repeat with keyboard navigation and a short window.
8. During a paused pipe in the gallery, choose **Name** and then
   **Newest first**. Verify that the last choice orders the available
   cells before EOF. Repeat and choose **Original order** during the
   pause. Confirm the exact source sequence and that later paths append.
   Scroll away from the selection and choose **Shuffle**. Check for
   **Shuffling…** beside the count after a short delay. Restore
   **Original order** and confirm that the same row remains in view.
   After discovery, narrow the gallery and enable Info. On a large list,
   switch from **Name** to **Shuffle** while sorting, then cancel with
   **Original order**. For slow operations, check that only the latest
   cue replaces the position at the top left. The position should return
   on cancellation or completion. Check that the cue leaves cells in place
   and accepts clicks through to the grid. Verify that **Sorting names…**
   advances before **Merging…** and neither counter exceeds its total
   or sits at the total. Shuffle and Reshuffle should show the collection
   size if slow. Quick operations should finish quietly.
   Try **Newest first** on a large loaded collection. With a slow
   **Reading dates…** count, switch views, toggle `i` twice, switch tabs
   and return. Check for one advancing count when visible, a steady tab
   strip and the path at the bottom of image view. Repeat with **Snapshot**
   present. Hide Info and check that sorting continues without a cue.
   Restore Info and add a file to a watched folder during the wait.
   Check that the cue remains. Once Newest
   is displayed, choose Oldest and switch back to Newest before Oldest
   finishes. Check that the new request has its own cue until it finishes.
   Switch to **Name** during a date sort and check
   that the date count disappears. Scroll a repeated image partly out of
   view during the wait. Verify one change of order, the same occurrence
   at the same height where bounds allow and a separate highlight.
   Repeat with search active, then press Home while sorting and verify
   the gallery follows the new first row.
9. Choose **Shuffle** while browsing one directory and relaunch. Check
   that the method persists with a fresh sequence. Change the order while
   browsing a list or pipe, then reopen the directory. It should still use
   Shuffle. Restore Original order in the directory.
10. Feed several screens of test images to a Name gallery, pause, then
    send paths that sort before the existing cells. Scroll or navigate
    during the pause and check that later batches keep your place and
    the selected occurrence. Include a repeated path and check its
    position after the final batch. Repeat while holding a press over a
    cell, while a context menu is open, while dragging the scrollbar,
    and while dragging a thumbnail into another app. Check that the grid
    holds still during each interaction. In a separate run, open a cell
    during the pause and check that the same occurrence stays open as
    new paths arrive. Return to the gallery, press Home before another
    early-sorting path arrives, and check that the viewport and outline
    follow the top again.
11. Compare a large local collection with a mounted one in **Name**,
    **Newest first**, and **Oldest first**. Record time to the first
    usable thumbnail and to the final order. Check that scrolling and
    opening thumbnails remain responsive and that nearby thumbnails
    stay available as new batches change their positions. Compare the
    final order with a launch that received all the same paths at once.
12. In a large watched gallery start **Newest first**, select a cell
    and scroll. Note the **Reading dates…** count. Before it finishes,
    sort two other tabs by date. Verify thumbnails load in the active
    tab and that the first count advances or finishes without resetting.
    Check the selected occurrence and scroll position on return.
    Repeat while a sorted pipe is still receiving paths. Change one
    watched file and remove another while away. Verify the final ranks,
    then close or replace a tab during a read and check that late
    results never change the replacement.

### Folder, then Name

1. Open a recursive gallery using the numbered albums from
   [Sort a collection](usage.md#sort-a-collection). Check the listed order
   with `--sort folder`. From inside `collection/`, run
   `pview -rg --sort folder 'Album 10' 'Album 2/page2.jpg' 'Album 2' 'Album 2/page2.jpg'`.
   Check that Album 2 and its descendants still come before Album 10,
   and that all three occurrences of `page2.jpg` under Album 2 are together.
2. Highlight one of the repeated entries, choose **Sort by → Name**, then
   choose **Sort by → Folder, then Name**. Check that the same occurrence
   stays selected. Search for `page` and check that matches keep their
   relative order.
3. Add `page3.jpg` directly under Album 2 and check that it appears between
   its `page2.jpg` entries and `page10.jpg`. Press F5 and check the same
   order after Refresh.

## Gallery activation

1. On macOS and Wayland, open two windows side by side. Highlight a cell
   in one gallery and focus the other window. With click-to-focus, click
   a different cell in the inactive gallery. The gallery should keep the
   original highlight. Click again immediately and check the clicked image opens.
2. Repeat with pointer-driven focus. Once the gallery has focus, a single
   click should open the image. Record whether a quick entry and click
   needs another click. Focus and press can arrive together or separately.
3. Refocus the other window before each check. Try a right-click, a
   [file drag](#drag-a-thumbnail-to-another-app), a scrollbar drag, and
   window drags from a gap, the background and a cell with Command or Alt.
   Each should work on the first press without opening a cell. After a
   focus-only click, check that arrows and Enter still open the chosen image.

## Slow thumbnail and image loads

1. Open a slow folder in the gallery. Expect gray pending tiles and a
   delayed three-dot wave on active cells only. Scroll quickly, then stop.
   Check for no motion while scrolling, two waves at most per job and
   still dots during longer waits. Check that selection, animation badges,
   transparent pixels, error crosses and discovery counts remain clear.
2. Open a pending tile. Expect larger dots at the center after 150 ms.
   Navigate away and back. Check that stale dots disappear on navigation,
   failure and completion. Repeat with Reduce Motion on macOS. Expect still
   tiles without dots and a static “Loading…” in the empty image view.

## Gallery preview handoff

1. Open a slow, large portrait or landscape with `pview -g`. Wait for a
   sharp thumbnail, then press Enter. Check the full framing, EXIF orientation
   and absence of loading cues even after 150 ms. Pan and zoom before the
   image sharpens. Repeat in fit mode and with a reduced final image.
   Check that the view stays put.
2. Repeat with a small file and an unavailable file. Check for immediate
   completion or an error without lingering preview pixels. Navigate quickly
   between duplicates and drop a new selection during a load. Check that
   the previous preview disappears and never enters history on its own.
3. For a repeatable comparison on each platform run
   `cargo test --locked --bin pureviewer measure_gallery_preview -- --ignored --nocapture`.
   The test opens synthetic local 1536 × 1024 JPEG and PNG files after the
   gallery has decoded them. Compare retaining and discarding the texture.
   Exclude run 0, then compare median times from gallery exit to the first
   image mesh and final mesh. Budget samples after each frame can miss
   short-lived allocations. Record actual screen timing and process memory
   separately on a desktop.

## Image window opening size

1. Resize a floating gallery, then open a file, a sorted list and a pipe.
   Check gallery size and placement from the first visible frame. Repeat
   with a missing file and a large image that shows a preview. Neither
   result should resize the window.
2. In **Settings → Window → Open images at**, choose **Fit window to image**.
   Cancel and verify **Gallery size** remains selected. Change it again,
   save and restart. At 1× and 2×, open a 1 × 1 and a 3 × 2 image. Expect
   a 480 × 280 point floating window where display limits allow. Check
   that you can drag it, open the context menu and toggle File Info.
   The image should stay centered in Fit to Window. Press `1` and check
   that each image pixel occupies one physical pixel. Resize the window
   smaller and check that it stays that size. Repeat with rotated, wide,
   tall and ordinary photos. Only dimensions below the opening minimum
   should grow. The first selected image determines the requested size.
3. Open a slow file, or delay the first path with
   `(sleep 1; printf '%s\n' IMAGE) | pview -`. Expect gallery size after
   the 150 ms limit. Resize manually while waiting. The image should appear
   without a second resize. Immediately open a fast file and verify the
   image dimensions apply again.
4. Repeat with independent Finder windows. Interact with an existing
   viewer during a slow open. Check tiled and fullscreen placement, and
   verify navigation and replacing a collection preserve window size.

## Gallery opening size

1. Start with fresh preferences. On small and large displays at different
   scales, launch a folder with
   `pview DIR`, `pview -r DIR` and `pview -g DIR`. Check the
   [initial size](technical-notes.md#loading-and-window-sizing) in a floating
   window with panels or the Dock visible. At 1512 × 920 usable points,
   expect about 1285 × 782 and five columns by three full rows at 256 points.
   On macOS check for even margins within the usable screen, including
   with the Dock on the left or right. All four edges should be visible.
2. Move or resize during discovery and open a thumbnail. Check that the
   top-left loading count keeps advancing over the image even with File Info
   off. With File Info on, expect the position once sorting catches up.
   Press `g` and check the window keeps your position and size. Open a file directly and verify
   image sizing.
3. On macOS open another folder from Finder and verify the new gallery
   centers on its own screen while the first window stays unchanged.
   On Hyprland, compare all three commands on a floating window. A local
   folder should open at the same size as `-g` without staying one column
   wide on a large display. Try a tiled layout and verify the compositor
   retains control without repeated resizing.
   On Wayland, also run `pview` without arguments before and after saving
   a gallery size. Compare the first floating frame with a folder launch.
   Resize the empty window and reopen a folder. The gallery preference
   should be unchanged. Repeat the empty launch tiled and on a smaller display.
4. Resize the focused floating gallery, release and pause. Relaunch with
   each command from step 1. Check that the chosen width and height return.
   Try a width close to the usable screen width. Open a file directly,
   resize it and switch views twice. Reopen a folder and verify that the
   last gallery size still wins. On Hyprland, focus another window, then
   immediately resize the gallery as it regains focus. Verify the new size
   on relaunch. Repeat with a floating gallery that has had focus since
   launch. Resize with Super+right drag if that is your configured binding.
5. Open on a smaller display and verify all edges fit. Return to the larger
   display without resizing and check for the original dimensions. Try
   fullscreen, maximization and a known tiled layout, then reopen floating
   and check that none of those sizes replaced the preference.
6. Resize a second gallery while keeping the first open. Open a third
   gallery and check it uses the second window’s size. Repeat with
   overlapping Finder windows on macOS, then quit and relaunch.

## Thumbnail gallery

1. Open a single file with `pview -g` and check for exactly one cell. Repeat
   with a mixed selection containing duplicate paths, portraits, landscapes
   and corrupt files. Verify a black background, still center crops, no
   filenames, a subtle outline and crosses in failed cells.
2. Use arrow keys, wheel and trackpad. Click and press Enter to open images
   with uncropped framing and normal controls. Navigate in image view and
   return with `g`. Check the highlighted occurrence and minimal scrolling,
   including in a window shorter or narrower than a cell.
   Check Home, End, Page Up and Page Down on Gentoo and their Fn + arrow
   equivalents on macOS. Hold each key in a shuffled gallery with a partial
   last row. Check that the outline stays visible without wrapping and Enter
   opens that cell. Repeat with one column and during discovery. Confirm an
   open menu or dialog blocks navigation and image-view Home restarts animation.
3. Try every [size and shortcut](usage.md#thumbnail-gallery). Check detail
   at different display scales, both size limits, persistence on restart
   and selection through rapid resizing. At 1,096 logical pixels wide
   with the default preferences, expect four 271-point square tiles
   separated by three 4-point gaps.
   Resize across column changes down to one column, including at a
   fractional scale. Check for square crops, thin even gaps, no wide
   margins or seams, and a stable highlight while scrolling and resizing.
   Confirm the empty launch history
   contains only images actually opened.
4. Repeat the paused pipeline above with `-g -`. Confirm the first thumbnail
   appears before the next record, and that appending preserves position.
   Try `-rg` on a nested directory and compare the order with image view.
5. Scroll rapidly through large local and Samba collections including
   oversized images. Record peak memory and responsiveness. Toggle views,
   replace the session by dropping a file, and quit while work is pending.
   Scroll back one page and check for immediate reuse of nearby thumbnails.
   Compare time to the first visible cells and to a complete grid. Check for
   stale results, missing retries and delays after a share recovers. With
   multiple windows, record combined peak memory and repeat after closing one.
6. In a floating gallery window, hold Command on macOS or Alt on Linux
   and left-drag from a thumbnail, then from blank space. The window should
   move both times. Release the modifier before the button and verify the
   gallery stays open with the same selection.
7. Without modifiers, drag from a gap between cells, an empty slot in a
   partial row and below the grid. With gallery styling off, try the
   outside inset too. Release over a thumbnail and check that the window
   moves and the selection stays in place. Repeat after scrolling and
   resizing. Clicking empty space should do nothing.
8. Drag from loaded, loading and failed cells. The window should stay put.
   Dismiss Sort by on blank space and on a cell. Neither should move the
   window or open an image. A subsequent click on a cell should open it.
9. Open a slow folder without `-g`, then repeat with `-r`. Look for a
   translucent count over the top-left cell. If the count stays at zero
   for half a second, expect **Waiting for folder…** until the first
   image arrives. Repeat with `--sort shuffle` and check that a nonzero
   count replaces the message while the grid is still empty. Replace the
   folder and check that the old message clears. Repeat the paused pipeline
   with `-g -`, adding `sleep 5` before the first `printf`. Check for zero
   during the first pause and one during the second. In the default
   960-point-wide window, use 192-point cells (press `-` once from 256).
   Click where the count overlaps the first thumbnail, avoiding the gap
   around it. Check that the image opens and stays open as paths arrive.
   Repeat with light, dark and busy thumbnails.
10. In a separate run with `-g -`, send enough paths before the pause to
    fill at least two screens. Move the highlight to the second row.
    Scroll down one row with the pointer over the count. Check that the
    grid and highlight stay in place when the count disappears. Repeat
    in a narrow window and check that the count stays readable and the
    menu opens above it.
11. Repeat with `--sort name` on a large synthetic list. Check that
    **Loading…** counts discovered paths while input is open, including
    paths awaiting sorting. If sorting is still catching up at EOF,
    check that **Sorting…** shows the sorted grid count over the final
    discovered total. The first count should advance until the overlay
    clears. Repeat with a date sort and check that replacing the
    selection clears the old progress.
12. With fresh settings, expect no position after discovery. Press `i` to
    show the highlighted cell’s position without moving the grid. Navigate
    through repeated and failed cells, sort and shuffle. Check the position
    against the new order. Scroll and click through the label. In image
    view, check the same position at the top left above **Snapshot** when
    present, with file details at the bottom left. Navigate, zoom and pan
    over the plain count. Return with Escape and repeat with `g`. Open a
    filtered result and verify the count follows the matches. Rename the
    open file so it no longer matches. The count should disappear and
    return when you navigate to a match.
13. With **Show File Info** on, replace the collection with a large folder.
    Press `i` while the progress overlay is visible. The position should
    replace the overlay automatically when discovery and any remaining
    progressive sorting finish. Press `i` with the gallery
    menu open and confirm the setting stays on. Close the menu, press `i`,
    open an image and check that File Info is hidden. Enable it from
    **Options → Show File Info**, restart with a folder and verify that
    the position returns after discovery.

### Gallery and empty window frame

Run on macOS and Wayland with a fresh test profile and enough images to
scroll. See [gallery controls](usage.md#thumbnail-gallery).

1. Check that the floating gallery has rounded corners, a thin white outline
   and square thumbnails flush with the window edges. Scroll until rows
   are partially visible and check that they clip at the frame. Try all
   spacing choices and resize across a column change. Click and drag near
   the edges to check that the visible tiles and their hit areas agree.
2. Drag the grip and confirm the window moves without changing selection.
   Press × and release outside it to cancel. Then click × and verify that
   the window closes in the same way as the Close Window command. Reopen
   the gallery and try the grip and × with a menu or Settings open. Check
   that the open menu or dialog retains control of the interaction.
3. Switch between the gallery and an image on Black, White, Checkerboard
   and Custom Color. Check that the corners, outline, size and position
   stay fixed. In image view, leave the pointer over the image for two
   seconds. The grip and × should fade. Navigate by keyboard and check
   that they stay hidden. Move the pointer, hover each control and try
   dragging and closing. Select **Transparent** and check that the entire
   frame disappears only in image view. Try fullscreen in both views and
   check that the frame returns only where expected on exit.
4. Turn off **Settings → Window → Show rounded window frame** and choose
   **Cancel**. Check that styling remains. Then turn it off and choose
   **Save**. Check for the outside inset without the frame, grip or ×.
   Focus a second window and relaunch to verify the preference. Save it on
   again and verify the frame returns.
5. On macOS, check the system shadow over a light desktop. Open a PNG
   with the **Transparent** background and check that switching between
   gallery and image view clears and restores the shadow with the frame. On
   Hyprland, switch between floating and tiled layouts. Check that the grip
   leaves a tiled window in place and works again when floating.
6. Launch without paths, open a new window and add a blank tab. Check
   the same controls, outline, clipping, fullscreen and shadow behavior
   in both themes. Toggle the setting again and check both views after a
   restart. Click × in a blank tab and confirm the whole window closes.
7. With Recent images and Restore available, shrink the empty window.
   Scroll and press Tab to reach Open File, Open Folder, Saved galleries,
   Restore and recent thumbnails. Check that the grip stays clear, the
   tab strip still opens and dragging the scrollbar leaves the window in
   place. Dismiss a menu over a button and release × just outside it.
   Neither should activate the button below. Try the grip and × with
   Settings, a folder dialog and a native picker open.

### Folder view

1. Open a directory recursively with two direct images and two subfolders.
   Put the oldest and newest images at different depths in one subfolder.
   Enable file info and switch using the bottom-right folder button.
2. Expect folders first, each with a recursive count. The counter shows two
   images on a folder tile and a position out of two on either direct file.
   The folder containing both date extremes leads in Newest and Oldest.
3. Enter a folder, search for a filename and press Enter. Step through its
   direct matches and check that navigation wraps within the folder. Return
   to the gallery, clear the search and use Backspace or the up tile.
4. Check that dragging a file offers that file and dragging a folder does
   not offer a cover. With Live Updates enabled add a matching image and
   refresh with F5. Check the count changes just once.
5. Scroll, switch tabs and come back. Toggle the grid button and then the
   folder button. Verify both views keep their place. Repeat in a small
   window and check that clicking the button never opens the tile behind it.
6. In folder view with Path off, search for `sun` in a collection with
   `SUNFLOWERS/01.png` and `SUNFLOWERS/Extras/02.jpg`. Expect a folder
   count of two. Open it and check that both the file and Extras appear.
   Filter by PNG and expect only the direct file. Switch to the flat grid
   and check that neither filename matches. Enable Path to find the PNG again.
7. Hold D in the gallery and check that the view switches only once. Type
   `d` into search and verify it edits the query. Collapse the search,
   press D and check that the filter remains active. Go Back to restore
   the previous view. Reassign **Toggle Folder View** in Settings, save
   and restart. Check that the new key works and D no longer toggles.

### Gallery navigation history

1. Open a recursive collection in two tabs. In one, scroll down in folder
   view, search for a folder, select a file type and enable Match Case.
   Collapse search, enter a matching folder and clear the pill with Escape.
2. Use [Back and Forward](usage.md#go-back-forward-or-up) by keyboard and,
   if available, with mouse side buttons. Expect the original filtered list,
   collapsed pill, highlight and scroll position on Back and the unfiltered
   child on Forward.
   Confirm that the other tab has independent history.
3. Go Up twice from a direct child to reach the flat grid. Go Back, enter
   another folder and check that Forward no longer changes the view.
   Repeat with Backspace and the up tile. On macOS, verify that Command+Up
   goes up and Option+Up leaves the folder unchanged with default shortcuts.
4. Try the shortcuts while editing text, with a menu or dialog open and in
   image view. Expect no gallery traversal. Reassign Back in Settings,
   save, restart and verify the new shortcut on a fresh series of visits.
5. Remove a visited folder from the synthetic collection and refresh.
   Check that Back remains usable and Up stays within the collection.
   Replace the collection and verify that Back cannot reopen the old one.

### Gallery search

Use synthetic files on macOS and native Wayland. Include mixed scripts,
mixed-case names, repeated paths, long folder names and an image with
no extension. See [search controls](usage.md#search-the-gallery).

1. Scroll away from the top and highlight a repeated occurrence. Open
   search by keyboard with Info enabled. The bar should slide down and
   fade in above the grid. Check that the tiles and scrollbar stay put,
   the focused field has a caret and no inner border, and Info remains
   legible in narrow windows. Type `qfig+-` immediately. The window,
   thumbnail size and Info setting should stay unchanged. Enter on
   **No matches** should keep the gallery open. Escape should slide the
   bar up and fade in the query pill while keeping **No matches** visible.
   Press Escape again to clear the filter and restore the earlier position.
   In a wide window reopen search and click an exposed thumbnail beside the bar.
   Check that the outline moves to that occurrence without scrolling
   or opening it. Click another thumbnail to open it, then return to
   the gallery.
2. Click the sliders and turn on **Path**. Find an image by part of its
   folder name, then toggle **Match Case**. Clear the text with ×. Open
   the panel and select JPEG and PNG. Confirm that both groups appear,
   the panel stays open and both types have checks. Escape should leave
   the field focused with a badge of 4. Reopen, choose **Clear types**
   and click a thumbnail outside the panel. Expect the same highlight,
   a badge of 2 and no image opening. Try **Other**.
   Refocus the field and type a query. Click a match and check that
   the query and filters stay in place. Move with the arrows and open
   with Enter. Repeat with the window inactive. The activation click
   should leave the old outline in place and the next click should open.
3. Refocus search with Command+F or Ctrl+F. Press Down, move the highlight
   and open a match. Browse across both ends of the results. Return to the
   grid, refocus search and edit the query. Press Escape twice and
   check that the occurrence you browsed to stays highlighted. Apply a
   filter again, drop a new collection and check that all filters clear.
4. Repeat while [streaming](#progressive-stdin-selections) and during
   [live changes](#live-changes-in-one-folder). Sort, scroll, drag a
   thumbnail and use Copy Image. Check that each action targets the
   displayed occurrence. Rename or delete the only match, then add a
   new one. A tracked rename out of the results should keep an open
   image visible. Separate removal and arrival events can return to
   the gallery.
5. On large synthetic collections, edit and clear the query rapidly
   while scrolling. Check for input delays, stale hits, and jumps when
   sorting finishes. Check that search and progress labels remain legible.
   In both grids, select PNG and highlight a repeated match far down the
   list. Refocus search and narrow and broaden the text while keeping
   that match. Clear with the field ×, Backspace on the last character
   and Select All followed by Delete. Each time, check the same occurrence
   stays visible, the field stays focused and PNG remains selected.
   Repeat with a folder tile. Exclude the highlight and check that the
   first result is selected. After **No matches**, broaden the query and
   check that the old highlight does not reappear farther down the list.
6. Open an empty search and press Tab, then Space. The panel should
   slide and fade in below the sliders without shifting the grid.
   Use Space to toggle **Path**, then Tab and Shift+Tab to visit the
   controls. Check the focus outline and type checks in Auto, Light
   and Dark over bright and dark thumbnails. Resize to a short, narrow
   window. Tab to **Other** and check that the panel scrolls to it.
   Escape, reopen immediately and check that **Path** is visible again.
   With reduced motion enabled, both bar and panel should appear and
   disappear without sliding or fading.
7. With File Info off, select only PNG and collapse with the up chevron.
   Check that the PNG pill, filtered results, selection and scroll stay in
   place. Click the pill to edit. Repeat with a long query and several
   types, then with no matches. Try reopening halfway through the slide.
   Verify the pill stays clear of the grip and tabs in narrow windows.
   Click its × and check that all files return and no thumbnail opens.

### Live changes in one folder

1. On macOS and native Wayland, open an empty scratch folder with
   `pview --sort newest`. Save an image there, then publish another by
   renaming a hidden temporary file. Each thumbnail should appear once at
   the top. Try a slow copy with a pause halfway through. Confirm the
   completed thumbnail appears. Hidden files and nested images stay out.
   With **Show File Info** on, check that a quick save updates the position
   without a flash of **Sorting…**. If sorting a burst takes over 150 ms,
   the count should replace the position until the grid catches up.
2. Repeat with a large local collection. Scroll partway down, open the
   context menu and save another image. The menu target should stay put.
   Close it and check the same row and highlight remain in view. Repeat
   during a cell press, a file drag and a scrollbar drag. Press Home and
   check that the next new first image becomes highlighted.
3. Open and zoom an image, then save another. Check the current image and
   zoom stay put. Return to the gallery. Check **Name**, **Folder, then Name**,
   **Oldest first**, **Original order** and **Shuffle** with new files.
   Original and Shuffle keep earlier cells
   in place. Drop a different folder during discovery and check subsequent
   saves in the old folder leave the new gallery alone.
4. In an empty folder in **Newest first**, start writing image A and
   pause once its cell appears. Save B. Press Right then Left to select B
   and stop following the top. Finish A with a later modification time.
   Check that A moves ahead of B without a duplicate and B stays highlighted.
   Repeat in **Oldest first**, pressing Right then Left to select A before
   finishing the save. A should move after B and stay highlighted.
5. Overwrite an open image with visibly different content. Verify the
   image and thumbnail refresh. Repeat while navigating away and back
   with neighbor prefetch enabled. Try a slow save and an atomic replacement.
   Open the context menu on a thumbnail, replace the file, then check
   that **Copy Image** cannot publish the old image or a neighbor. Repeat
   during a press before starting a file drag.
6. In **Name** order, rename an open image across the sort order.
   A paired move should keep it open with its new path. For separate
   notifications expect removal and a new cell. Try an ASCII case-only
   rename on macOS and check for duplicate cells. Move an image outside
   the folder, then repeat with a hidden destination. Neither old name
   should remain. Delete the open image from the middle, then the end.
   Check the next surviving neighbor, then the previous one. Repeat
   after scrolling down and removing the image anchoring the visible row.
7. Delete the last image, then save another. Expect an empty-folder
   message followed by a usable new thumbnail. Replace the collection
   during a write and confirm late changes leave the new gallery alone.
8. On a mounted share record which same-client and remote-client writes
   arrive, and verify that Refresh shows missed images. See
   [folder notification limits](technical-notes.md#folder-notifications).

### Live changes in a selection

1. On macOS and native Wayland, create local scratch directories
   `cats/`, `dogs/` and an empty `empty/`. Put a visible image in
   each of the first two. Run
   `pview -g cats/ cats/favorite.jpg empty/ dogs/ cats/` using one
   of the images in `cats/` as `favorite.jpg`. Check the initial
   Original order and repeat without `-g` to check image view.
2. Add images to all three roots. Check that the first image in
   `empty/` appears between the explicit file and the `dogs/` group.
   A new image in `cats/` should appear once at the end of each
   `cats/` group. Delete `cats/favorite.jpg` and check that its
   folder occurrences disappear and its explicit entry remains.
3. Switch between **Name**, **Folder, then Name** and the date orders.
   Save images in several roots close together. Use matching basenames
   and modification times to verify global order and stable ties. In
   **Folder, then Name**, check that each new image joins its parent
   folder’s group. Check that the same highlighted occurrence and scroll
   position survive the
   changes where possible. Repeat during a gallery press or open
   context menu and check that the pending target stays the same.
   Check that Shuffle appends new images and Original restores the
   directory groups.
4. Repeat with a large collection while discovery is still in progress.
   Detach a root by renaming it and check that a healthy root keeps
   receiving changes. Drop a different collection during a write and
   check that delayed changes leave the new gallery alone.
5. Repeat with `-r` and with the paths supplied through stdin. Check
   that file additions after directory discovery leave those
   collections unchanged.

### Refresh shallow folders

1. In a private scratch directory on macOS or native Wayland, create
   two folders named `before/` and `after/` and a relative symlink
   named `view` pointing to `before/`. Put a copy of the same visible
   image in both folders under the same name. Put a second, visibly
   different image only in `after/`. Open `view` alongside a separate
   healthy scratch folder with `pview -g view healthy/`.
2. Highlight the shared image, remove the scratch symlink and press F5.
   Check that the existing cells stay usable and
   **Folder unavailable. Refresh to retry.** appears. Add an image to
   the healthy root during the retry and verify it appears.
3. Recreate `view` pointing to `after/`. If the native backend reports
   the replacement and reconciliation already happened, record that
   automatic recovery. Otherwise check that the new image remains
   absent until you right-click and choose **Refresh**. Check that the
   warning clears, the shared image stays highlighted, and subsequent
   saves in `after/` appear through the renewed watch.
4. Repeat with an empty scratch root and use its context menu to refresh.
   In a large collection, repeat with F5 from image view while a write
   is in progress. With Info on, check that slow scans show file checks
   in the top-left area in both views. Look for a separate **Catching up…**
   count if a second listing after watch recovery is slow. Toggle `i`
   during a check and confirm that the count hides and returns. With
   Info off, check that a failed refresh still offers a retry and that
   **Path copied** remains available after clicking a path and hiding
   Info. Navigate during the check and verify that the
   surviving current image stays selected and the new image appears
   once. In the gallery, hold a cell press during a refresh and check
   that the pending target stays the same. Replace the collection during
   another refresh and check that late results leave the new view alone.
5. In a large sorted gallery, scroll down and highlight a thumbnail.
   Use [Hard Refresh](usage.md#open-files-and-directories) several times.
   Check that the highlight, scroll position and sort stay put, visible
   thumbnails reload and navigation remains responsive. Open an image
   and repeat. Check that the image reloads without rotating. On macOS
   verify that R and Shift+R still rotate in opposite directions.
6. Repeat the scratch symlink test with Hard Refresh. Check that the
   unavailable folder keeps its entries, the warning clears on recovery
   and a later save appears without another shortcut.

### Pause updates in one tab

1. Uncheck **Options → Live Updates** in an empty tab. Open a large folder
   and check that discovery finishes. Press **i** to hide and show
   **Live updates paused** in the gallery and image view.
2. Open the same folder in a new tab. Add a picture and confirm that only
   the new tab updates. Switch back and verify the search, sort, scroll
   position and highlight. Use F5, then Hard Refresh after another edit.
   Both should pick up changes and leave the first tab paused.
3. Replace the first collection with several folders at a limited depth.
   Save and reopen the tabs and try tab recovery. Check each tab’s choice.
   Edit a nested folder while paused. Resume Live Updates and verify that
   changes within the chosen depth appear, including a later save.

### Skip automatic folder rescans on macOS

1. Start with fresh preferences. In **Settings → Experimental**, check
   that **Skip automatic folder rescans** is off. Try both themes and a
   compact window. Tab to the switch and check that the warning is legible
   and Save stays accessible. Toggle it, cancel and confirm it is still off.
2. Open a scratch network folder in shallow and recursive tabs. On a
   share that requests a rescan on each save, compare repeated saves
   before and after enabling the switch and saving. Expect fewer broad
   rescans. Files reported by name should still update. Check a new tab,
   another window after focusing it and a fresh launch.
3. For any missed changes, try **Refresh (F5)** and **Hard Refresh**.
   Both should pick up changes even with **Live Updates** paused and
   leave it paused. Resume updates, disable the experiment and save.
   Check that the original rescan behavior returns.

### Refresh recursive folders

1. Put distinct copies of `same.png` under `tree/a/` and `tree/b/`.
   Run `pview -rg tree tree/a tree`. Highlight the last copy from
   `tree/b/`, search for `same` and scroll away from the top if possible.
   Move `tree/a/` outside the tree and add a populated sibling. Without
   pressing F5, check the new contents, surviving highlight, sort, search
   and scroll position. Save another image in the new subtree.
   The unavailable explicit root keeps its old entry. Restore it and retry.
2. Repeat with `--max-depth 2` and an initially empty tree. Add images at
   depths 1, 2 and 3. Check that only the first two appear automatically.
   Move a populated folder across the depth boundary in both directions.
   Check the same results after F5.
   Open one, replace its pixels, use Hard Refresh and check it stays open
   with the new pixels. Add a directory symlink and verify it stays excluded.
3. On a large tree, replace the collection during Refresh. Check that no
   earlier results appear. Retry with an unreadable child and verify that
   its cells survive while readable siblings update. Restore permissions
   and check that another Refresh reconciles deletions.

4. In a fresh process, open a tree with 4,095 direct child directories
   and no deeper directories. Confirm that saves appear automatically.
   Add an empty directory to cross the limit and press `i` if needed.
   Check **Snapshot** with the
   gallery position. In image view, toggle **Options → Show File Info**
   and check that the status and image details appear and disappear
   together. Restart to verify the preference. With Info hidden, verify
   F5 and the Refresh menu still work. Repeat the shortcut in an empty
   recursive folder. Show the panel and use Tab and Enter to expand it. Repeat
   with several folders and a file between them. Check the original input
   numbers and confirm that the panel shows no paths. Opening details
   should rotate the chevron and slide the details into view without
   changing the panel width. On macOS, enable Reduce Motion and verify
   that the panel and details appear immediately. Remove one folder,
   refresh, restore it and retry. The oversized tree should return to
   **Snapshot** while smaller covered inputs still update. Remove the
   extra directory, retry with F5 in a fresh single-root window and check
   that the warning clears and new saves appear automatically.
5. Check both appearances at normal and high display scale. Narrow the
   window, open search and start a slow sort. Check that progress shares
   the panel and stays clear of search. Click **Refresh**, then try F5
   with the grid focused. The button should stay put during **Checking…**.
   In a short window, close search to see any collapsed details.
6. Scroll a long list of folder details. The grid and image zoom should
   stay still. Replace the collection with one shallow folder and verify
   the previous status disappears.
7. On macOS open 65 distinct small recursive roots in one collection.
   Confirm that the last one reports **Folder stream limit reached**.
   Repeat with one alias replacing the last root. All should update.
8. Compare time to the first painted thumbnail and keyboard or scroll
   response during discovery, a burst of writes and recovery. Repeat
   with a late first image and with two windows sharing a subtree.
   Close or replace the first collection during loading, then retry
   the second. Confirm the old window contributes no later changes.

### Gallery scrollbar

1. Scroll by wheel and check the thin thumb fades after a few seconds.
   Hover at the right edge to expand it. Confirm the last column stays
   clickable beside the track and the grid keeps its column count.
   Resize until all rows fit and check the scrollbar disappears.
   In both themes, compare the rounded thumb with the horizontal one on
   an overflowing Recent images row and the vertical one in a short
   Settings window. Check the fill matches the tab strip and the outline
   strengthens when the pointer reaches the track. Drag each thumb to
   the end. Verify that no image opens and the Settings footer stays put.
2. Drag to the partial last row and back while paths arrive. Resize during
   the drag and release over a cell. Check the window stays put and the
   current image remains unchanged. Click the track to jump to a row.
3. Compare rapid drags on local and Samba folders with 80,000 images.
   Record responsiveness, reads for rows passed over and time to the first
   thumbnail after release. For a repeatable local baseline with one small
   fixture repeated 80,000 times, run
   `cargo test --bin pureviewer measure_scrollbar_scrub -- --ignored --nocapture`.

## Drag a thumbnail to another app

1. On macOS and native Wayland, use synthetic static and animated images
   with spaces, non-ASCII characters, `%` and `#` in the names. Include a
   mounted share. Record names, sizes and SHA-256 digests before testing.
2. Scroll the grid so a row is partly visible. Leave another cell selected.
   Start dragging from the partial row and pause over another cell before
   leaving the window. On both platforms, check that the drag image shows the
   loaded picture you pressed with the correct orientation and proportions.
   Try small and large cells and different gap settings. Check Retina and
   standard displays on macOS and integer and fractional display scales on
   Wayland. Grab near a corner and near the center of wide, tall and
   transparent images. Check that the full square
   preview matches the tile’s size and crop, the grabbed point stays under
   the pointer, and transparent areas stay clear. Compare the feel with the
   previous small preview on a real desktop. Check that the icon disappears
   on every release or cancellation. Try a thumbnail still loading. The drag
   should start without waiting for a preview.
   Continue into an offline Firefox drop page that prevents navigation
   and reports file count, name, size and SHA-256 from the dropped bytes
   without uploading them. Expect one original file matching all recorded
   values. Repeat in a file manager with an empty scratch destination.
   Compare the copy and original.
3. Try Escape, a rejecting target, a drop back into PureViewer and a file
   removed after discovery. Check the original collection, selection and
   scroll position stay unchanged. Check that you can drag again and paste
   an image copied before the drag.
4. On macOS, open two folders separately from Finder in the same running
   [PureViewer app](#macos-finder-windows). Keep the first gallery visible
   and drag a thumbnail into the second window. Both windows should stay
   unchanged. Now drag the same file from Finder into each window. Both
   should open it. A drag from a separately launched terminal viewer into
   a Finder-opened viewer is also an external drop and should open the image.
5. Repeat a drag, click to open a cell, then drag the same file from the
   file manager into PureViewer. It should open normally. Repeat with a
   Finder-created window on macOS and a tiled window on Wayland. Check
   [window movement and menu dismissal](#thumbnail-gallery) after
   cancellation and after a successful drop.
6. On native Wayland, use a [video-capable build](install.md#optional-video-support)
   and [enable video playback](#experimental-video-playback). After
   relaunching, open two collection tabs with synthetic WebM and GIF files.
   Filter the gallery to WebM, close the filter panel, then press Escape
   once to collapse search. Switch tabs and return, then drag a matching
   thumbnail to the offline Firefox drop page. Repeat with the GIF filter
   and verify each drop reports exactly the expected original file.
7. On Wayland, repeat while switching focus quickly between PureViewer
   and Firefox around the start of a drag. If an interrupted press is
   rejected, the Firefox page should report no new drop. Also cancel a
   drag with Escape and try a rejecting target. Release the mouse button
   and pause briefly after each attempt. A fresh press and drag from the
   gallery should deliver the expected file to the offline page without
   reopening PureViewer.

## Still image downscaling

1. On macOS and Wayland, open a large photograph and a transparent PNG
   with fine diagonal lines or stripes. Resize the window in fit mode to
   about half and quarter size. Check for broken lines, false patterns,
   halos or color shifts against black and checkerboard backgrounds.
2. Zoom slowly through half size and toward actual size. Look for an
   abrupt change in sharpness. Rotate, pan and press `1`. Verify crisp
   individual pixels, correct edges and no jump in the point under the
   cursor. Repeat on a high-DPI display.
3. Switch rapidly between the patterned image and a solid one, then
   return to the first. Check for stale frames or pauses. Compare time to
   first display, navigation and peak memory with prefetch on and off.
   Repeat with a tight budget. The image should still display when the
   full image fits but [mipmaps](technical-notes.md#still-image-downscaling)
   do not. Check that thumbnails, previews, animations and reduced
   fallback images still look as before.

## Idle pointer in image view

Run separately on macOS and native Wayland. Try a floating window,
fullscreen and, on Wayland, a tiled window.

1. Rest the pointer over a still image. Expect it to hide after two
   seconds and the idle viewer to settle. Repeat over a playing animation.
2. Let the pointer hide before each action. Move it, scroll to zoom, then
   right-click to open the menu. Expect immediate visibility and a working
   first input each time. Leave the menu open and move outside its bounds.
   The pointer should stay visible.
3. Zoom in, then hold the primary button for three seconds before and
   during a pan. Expect the pointer to stay visible until two seconds
   after release. Also check the file path, tab controls and Settings.
4. With the pointer hidden, switch to the gallery by keyboard. Check
   that it reappears and stays visible. Repeat by switching focus to a
   second window, moving into another app and opening an empty tab.
   Returning to the image should start a fresh two-second wait.
5. In a collection of still images, let the pointer hide over the canvas.
   Without moving it, press Space, Right, Left and Enter. Expect it to stay
   hidden throughout each image change, including any loading delay.
   Move the pointer, wait one second and press Right. Expect it to hide
   about one second later.

## Image window shadows on macOS

1. Over a light desktop, open the same PNG with transparent margins in
   two windows, one with `--background white` and one with
   `--background transparent`. Expect a shadow only around the white
   window, even as the windows overlap and you switch focus.
2. In the first window, try Black, Checkerboard and Custom Color. Check
   that the shadow stays around the window. Switch to Transparent,
   enter and leave the gallery, then return to White. Watch for a lingering
   or flashing shadow around transparent content.
3. Enter and leave fullscreen. The shadow should return only in windowed
   view with an opaque background. In **Settings → Window**, turn off
   **Show shadow in image view**. Try Cancel, then Save and relaunch.
   Only Save should disable the image shadow. Check that the gallery and
   empty window still follow their own frame switch.

## Window, zoom, and context menu

1. Open a bright, opaque image against a dark desktop. Compare initial
   size to the saved opening preference. Check that the window
   has no title bar. With the rounded frame enabled, check that only
   the controls fade and the image stays at the same scale.
   Check edge and corner resizing. On Wayland, try floating and tiled
   launches. Once the image is still,
   sample idle CPU in a system monitor and record the result.
2. Check wheel zoom around the pointer and Up/`+` and Down/`-` around
   the window center. On macOS also check pinch. Open a small image and
   watch for a brief enlarged image before the window settles. The image
   should open without flashing larger. Enlarge the window beyond actual
   size, then shrink it. Without pressing
   `0`, check that the entire image stays centered and grows and shrinks
   proportionally. Repeat in fullscreen, after navigating between portrait
   and landscape images and after selecting a different small image from
   a large gallery window. Press `1`
   and check centered actual size and sharpness, including on a
   high-DPI display. Check that a manual zoom level survives resizing
   and that `0` restores automatic fit. After zooming, toggle the gallery
   twice with `g` to check that zoom is preserved. Open the gallery again
   and click the highlighted cell or press Enter to restore fit. Press
   `1`, zoom again, and repeat both gallery exits. Toggling back with
   `g` should preserve the temporary zoom. Clicking or pressing Enter
   on the same cell or a different cell should restore centered actual size.
3. Drag when the image fits to move a floating window. Zoom until the
   image overflows and drag to pan. Check that panning stops before the
   image leaves view. Command-drag on macOS or Alt-drag on Wayland
   should move the window at that zoom.
   On macOS, bring another app forward and click well inside the inactive
   viewer. Try a quick tap and a stationary hold, both with the pointer
   already over the viewer and after moving it there. The window should
   come forward without changing position. Drag the fitted image and a
   gallery gap and check that the pointer keeps its original offset from
   the window corner. Repeat in a second viewer opened from Finder, then
   click an inactive thumbnail to focus and click again to open it.
4. On macOS and Wayland, toggle fullscreen with `f`, then use `f` again
   to leave it with the same photo open. Check restored bounds and square
   image corners on macOS. Enter fullscreen again and hold Escape. The
   gallery should highlight the current occurrence without resizing, leaving
   fullscreen or reloading the folder. Release and press again to leave
   fullscreen. Another press should keep the gallery open. Repeat with a
   duplicate, a failed image, a directly opened file and **Toggle Gallery**
   reassigned. A direct open should show just one tile.
   - Open a result with a nonempty search. Separate Escape presses should
     return to the same filtered folder, collapse the bar, clear the pill
     and leave fullscreen. Start with the pill collapsed and check that
     the collapse step is skipped.
   - With a playing video, check that `f` leaves fullscreen without a pause
     or restart. Reenter fullscreen, change tracks and reopen **Tracks**.
     Hold Escape to close only Tracks. Press again to stop playback in the
     fullscreen gallery. Reopen the clip and check the start time and
     initial tracks. Repeat with a directly opened video.
   - On macOS repeat in a Finder window. Wait for each animation to finish.
     Each `f` tap should toggle once on release. In fullscreen image view,
     hold `f`, press Escape and release `f`. The gallery should stay
     fullscreen. Compare ordinary taps with **Fullscreen** in the image
     context menu.

   Check that Shift+Q leaves it open and lowercase `q` closes it. On
   macOS also try Command+Q. Test quitting from fullscreen and windowed mode.
5. While zoomed, panned, and fullscreen, open the context menu near each
   corner. Dismiss with Escape and an outside click. Check that the
   position, zoom, and fullscreen state stay as they were. Hold Escape in
   a submenu and check that only the submenu closes. Repeat with the
   color editor and About dialog. Check that a windowed empty viewer
   stays empty on Escape.
6. In a short window, scroll the menu to **Close** and dismiss with Escape.
   Enlarge the window and reopen. All actions should appear together
   when there is room. Try each with both a pointer and the arrow keys
   plus Enter. Keep a second viewer process open to verify **Close**
   affects only the current window.
7. Compare the menus on macOS and Linux. Right-click a still image, a playing
   and paused animation, the gallery, an empty window and an error
   placeholder. Check that **Open** comes first, **Options** sits directly
   above **Settings…**, and **About PureViewer** and **Close** share the last
   group. Check that separators appear only between visible groups. On an
   animation, Down should move from **Restart** to **Rotate Left** across
   the separator.
8. In the gallery, open **Options** with the pointer and with Right or Enter.
   Check **Show File Info** and **Live Updates** with and without platform
   pinning support. When pinning is available, check that its menu label and
   shortcut hint match the platform. Return to the top level with Left or
   Escape. Check the **Settings…** hint on each platform and that **Refresh**
   shows F5 when available. Compare a refreshable folder with a file
   selection that has no Refresh action. Use [Copy an image](#copy-an-image)
   to check menu navigation when the pointer has no copy target.

### Waking a Wayland display

1. Open a directory, select an image and switch to another workspace.
   Turn the DisplayPort monitor off for 20–30 seconds with its power
   button. Turn it back on and stay on the other workspace for at least
   ten seconds. Expect no unresponsive application warning.
2. Return to the viewer. Check that the same image is visible and that
   navigation, zoom and pan still work. Compare gallery scrolling, zoom
   smoothness and idle CPU and GPU activity with the previous build.
3. Repeat with automatic screen blanking and wake. Record each result
   separately, including whether the compositor reported a display
   disconnect. If a protocol trace is available, check that each
   compositor ping received a matching pong before returning to the viewer.

### Tiled windows on Hyprland

1. Start tiled. Left-drag a fitted image, the gallery grip and a gap
   between thumbnails. Disable gallery styling and drag the outside inset.
   Repeat outside the empty window’s prompt, while
   loading and on an error placeholder. The window should stay tiled.
2. Zoom until the image overflows and drag to pan. In the gallery, scroll,
   drag the scrollbar and click a thumbnail. Each should work normally.
3. Hold Alt and drag on the fitted image or gallery background. Check that
   Hyprland handles the move as it does for other explicit window drags.
4. Switch between floating and tiled without reopening PureViewer. Try
   matching the floating and tiled dimensions. Ordinary drags should move
   the floating window immediately and stop moving it when tiled again.

## Mixed-script text

1. With [CJK fonts installed](install.md#text-fonts) and File Info off,
   launch a fresh process with a file named `étéやる気猫简體한.png`.
   Press F6 and wait for any initial boxes to clear without further input.
   Check the filename, then press F2, enter `City東京汉字한국` and save.
   Check the editor, saved name and gallery search for readable text.
2. Open `简汉骨.png` before `骨あ.png` and repeat in reverse order after
   restarting. Check that 骨 keeps its Japanese form alongside kana.
   Repeat in a second window on macOS and check the menu symbols.
3. On Linux with CJK coverage, run
   `PUREVIEWER_REQUIRE_CJK_FONT=1 cargo test --bin pureviewer gallery_tests::tabs`.
   Without matching fonts, check that missing characters leave the
   surrounding text and controls usable.

## File information

1. Open a directory containing a path such as `Summer photos/été 猫.png`.
   Open that image from the gallery. Confirm the panel defaults to hidden.
   Press `i` and check that the panel shows the absolute path and
   available dimensions, file size, format and modification time.
   Compare **Modified** with the local filesystem time, including seconds,
   for two files with different dates. Check both **Newest first** and
   **Oldest first**, then replace a file and verify its new date appears
   with the new image after a live update or **Refresh**.
   Verify the accented and Japanese characters are readable and share a
   visually aligned line in a mixed-script name such as `été やる気 猫.png`.
2. Zoom, pan, rotate, and enter fullscreen. The panel should stay at the
   window's lower-left corner. Click the path and paste into a text editor.
   Expect the complete path and no movement or zoom in the viewer.
   Check that **Path copied** appears at the top center for three seconds.
   Click again before it disappears. A single notice should last three seconds
   from the latest click. Verify the panel stays open and keyboard shortcuts
   still work. Repeat with a long path. It should stay on one row when
   there is room, wrap near the right edge as the window narrows, and
   preserve the filename when directories are abbreviated.
3. Navigate in both directions. Drop another image or selection. The
   panel should follow the displayed image. An error placeholder carries
   no file information from the previous image.
   On macOS and Wayland, open a corrupt gallery cell and a missing file
   by relative path. Check the symbol, reason and filename remain visible
   with just the requested absolute path in the panel. Repeat the narrow
   window copy check with a long mixed-script path and confirm **Path copied**
   appears here too. Drag outside the panel, toggle fullscreen, navigate
   back to a valid image and verify its details.
   Press `i` on an error, quit and relaunch to verify the saved choice.
4. Toggle **Options → Show File Info** and check its saved state after
   restarting. The context menu has a single File Info control.

## Backgrounds

Open **Background** near each side of the window. Check that the main
menu stays visible and the submenu opens beside its row, flipping left
near the right edge. Narrow the window and check that all labels remain
readable and aligned beside a separate column marking the current choice.
Use Right and Enter to open, then Left and Escape to return to the same
row. Check that choosing a preset, clicking outside, or switching windows
closes both menus.

1. Place a contrasting window behind an image with transparent,
   semitransparent, and opaque regions. Zoom and pan, then switch among
   backgrounds. Verify that only margins and transparent areas change
   and that the image stays in place. Check what shows through in
   **Transparent** mode and record any compositor rules in effect.
2. In light and dark themes, open **Custom Color…** near a corner of a
   short window. Check that the panel opens near the pointer and stays
   within the window as you drag its title. Scroll to the picker and drag
   across it. Only the color should change. Check that the swatch, picker
   and hue strip line up. Tab through Hex, the picker and the action buttons.
   Check that focus stays visible. Enter an invalid hex value and check
   that the format hint appears and neither Enter nor Apply commits it.
   Click outside and switch windows. The draft should remain open and
   the image and window should stay put. Try Escape, **Cancel** and Enter
   with Cancel focused on separate edits. Each should discard the draft.
   Apply a valid color and focus a second viewer to check the saved choice.
   In the [screen eyedropper prototype](research/screen-eyedropper.md),
   choose **Pick** and click an opaque sRGB patch in a second window. Compare
   its hex code and the live background before applying. Include black, white,
   primaries, `#2659BE` and `#0A2040`. Verify Cancel restores the old background.
   Repeat on each display at different scales, including fractional scaling
   and monitor boundaries. Record profiles, prompts, denials, backend version
   and the hex values. Check wide-gamut and HDR separately.
   Try cancelling the pick, closing the editor during a pick and picking again.
   With no service or a missing helper, check that manual entry still works.
   Confirm that the clipboard stays unchanged. In Edit Tab, apply the sample
   and cancel the tab edit. Check that the tab and background keep their colors.
3. In **Transparent** mode, check secondary click and dragging over
   margins, edge and corner resizing, shadows, and fullscreen entry
   and exit. Confirm that the window restores its bounds and clipping.
4. Try the [single-window background examples](usage.md#keep-a-background-in-one-window).
   Check that the empty prompt follows [Appearance](#appearance) until you open an image.
   Verify **Background (This Window)** fits in a narrow menu. Apply a
   custom color, switch tabs and views, navigate, refresh, and replace
   the collection. Confirm that the color persists.
5. In another ordinary window, save a different color and change thumbnail
   spacing. Refocus the first window. Check that only the spacing follows
   the other window. Change the local color and preset again. Verify that
   a fresh launch without the flag and a new Finder window on macOS both
   use the other window’s saved background and custom color.

## Loading, errors, and photo orientation

1. Open a small image on fast storage. Check that the image appears
   without a loading cue. Open a large image within the budget on slow
   storage. Check that the [cue](#slow-thumbnail-and-image-loads) appears and
   disappears when the image arrives. Try moving and quitting the viewer
   during a slow load. The loader's timing can also be exercised with
   `cargo test --locked loader::tests`.
2. Run `cargo run -- tests/images/corrupt.png`. Verify that the
   broken-image symbol, reason, and filename appear. Check window
   movement and quit. Repeat with a missing path and an unsupported file
   and check the reason in each case.
3. With the default budget, open `tests/heic/oversized.heic`. Confirm it
   shows “Image too large”, names the file, and still accepts `q`. Then
   open a small image on the same setup and confirm it displays.
4. Open `tests/images/corners-rotate.png` and
   `tests/images/corners-mirror.png`. Compare with
   `tests/images/corners-untagged.png`. Check orientation and initial
   window dimensions, then press `0` and `1` and verify orientation
   stays correct.

## Copy an image

Use synthetic files and a disposable clipboard. Run on macOS and native
Wayland. Record the viewer revision, compositor, clipboard manager and
receiving app versions.

1. Copy a transparent PNG with a partially transparent pixel. Paste twice
   into an editor and a local browser paste target. Check PNG type, original
   dimensions, alpha and absence of source metadata or paths.
2. Open an EXIF-rotated JPEG, turn it clockwise, zoom and pan. Copy and
   check that the full image has both rotations and no viewer UI.
3. Return to the gallery. Highlight another image and copy the JPEG from
   its thumbnail. Check source orientation alone and an unchanged highlight.
   Open the gallery menu over a gap, scrollbar or empty space and over a
   failed or animated thumbnail. Check that **Copy Image** is disabled
   wherever the menu opens and that the pointer and keyboard cannot activate
   it. Check that **Copy Image** is absent in animated and error image view.
4. Copy a reduced view. Expect full dimensions or a visible error. Remove
   or replace the source before copying and check that the previous clipboard
   survives. Right-click during a gallery resize and check that no other
   thumbnail becomes the copy target.
   During a slow copy, try a newer copy, a path copy, focus loss and a file
   drop separately. A late result must never overwrite a newer copy.
5. Check paste after closing one window and after exit. On Wayland compare
   runs with and without a clipboard manager. Disconnect and reconnect
   the seat’s last pointer or keyboard while the viewer stays open. Repeat
   the copy with that device and paste twice. Verify that dragging files
   into the viewer still opens them. See [clipboard limits](technical-notes.md#image-clipboard).
6. Copy one still in the gallery, then
   [drag a different thumbnail](#drag-a-thumbnail-to-another-app) to a
   file receiver. Paste into an image editor and check that the first
   image is still on the clipboard. Repeat with a drop back into PureViewer.
   The gallery and highlight should stay unchanged. Then drag a file from
   a file manager into the viewer and check that it opens.

## Rotate the current image

1. Open a photo with EXIF orientation. Try `r`, Shift+R, and both
   context menu actions. Verify the turn directions, that opposite turns
   cancel, and that four turns return to the starting orientation. Check
   that the window bounds and source file stay the same.
2. Repeat in fit mode, at actual size, and after zooming and panning.
   Check that fit adapts, actual size stays at one display pixel per
   image pixel, and the same image point stays centered where the pan
   limits allow.
3. Rotate an image in a directory, move away and back, and check that
   the turn is remembered. Drop the same directory into the viewer,
   open that image from the gallery and check for its EXIF orientation.

## Keyboard shortcuts

Use two windows with the same disposable profile and a folder with at least
four images. Repeat in both themes on macOS and Linux.

1. In **Settings → Shortcuts**, find an action by name, key and context.
   Check the search field and footer while scrolling with Tab and Shift+Tab.
   Repeat in a 320 × 260 window using the category selector.
2. Select **+** for **Next Image**. Try Left, G and the tab shortcut.
   Check the conflict or reservation message and disabled **Add**.
   Press Escape. Settings should stay open and the row should be unchanged.
3. Add N to **Next Image** and **Move Right**. Cancel Settings and verify N
   has no effect. Repeat and Save. Check N, Right and Enter advance once in
   image view, Left goes back, and N moves one thumbnail in the gallery.
   Type n in gallery search, tab rename and Settings without moving.
4. Replace a rotation key with a modified letter. Remove another binding.
   Check the old keys, new keys and menu hints after Save, switching windows
   and restarting. In the macOS menu bar, click **Next Image** and the
   unassigned action. Expect each command to run exactly once.
5. Check the quick Open Folder key still bypasses options. Restore defaults
   and Save. Check the original shortcuts and hints in both windows.

### Tab shortcuts

1. Open a gallery. In **Settings → Shortcuts**, search for **Tab**.
   Replace **New Tab** with T, **Next Tab** with N and **Previous Tab**
   with P. Remove the **Close Tab** shortcut and add W. Save.
2. Press T twice to open two empty tabs. Check that the old shortcuts do
   nothing. Use N and P to wrap around the tabs. Return to the gallery
   tab and type tnpw in search. The tab count and active tab should stay
   the same.
   Press Down, then W. Only the active tab should close. On macOS, check
   the File and Go menu hints, including the last tab.
3. Restart, check that the edits persist, then restore defaults and save.
   Check the [default tab shortcuts](usage.md#collection-tabs) again.

### Switching to a tab by number

1. Open a photo in the first tab and zoom in. Add two tabs and use the
   [position shortcuts](usage.md#collection-tabs) for 1, 2 and 9. Expect
   the photo, the second tab and the last tab. Press 1 with the same
   modifier twice. The photo should keep its zoom. Plain 1 should still
   select Actual Size.
2. Try position 8 with three tabs. Expect no change. Move the first tab
   to position 2 and check that the shortcut for 2 now opens the photo.
   Add tabs until there are ten. The shortcut for 9 should open the tenth.
3. In **Settings → Shortcuts**, replace **Switch to Tab 2** with B and
   save. Restart with a gallery in the first tab. Add a second tab if
   needed and return to the first. Press B to open the second tab.
   Return to the gallery and type b in search. The tab should stay put.
   On macOS, check that **Window → Tabs** shows B beside the second tab.
   Restore defaults and save.

### Reopening closed tabs

1. Open three [collection tabs](usage.md#collection-tabs). Give the middle
   tab a name and a color, then zoom in on an image in it. Close it with
   Command+W on macOS or Ctrl+W on Linux. Close the next tab from the list.
2. Press Command+Shift+T on macOS or Ctrl+Shift+T on Linux and hold it.
   Only the last tab closed should return. Release and press again. Expect
   the middle tab in its old position with its name, color, image and zoom.
   Check **Open → Reopen Closed Tab** in the context menu is now disabled.
3. Filter a folder gallery, scroll partway down and switch tabs. Close
   that inactive gallery from Tab Manager, dismiss the manager, then reopen
   from the context menu. Check the filter, selection and scroll position.
4. Remap **Reopen Closed Tab** in Settings, save and close a tab. Check
   the new key, the previous key and the menu hint. Restore defaults.
   On macOS, check **File → Reopen Closed Tab** in a second window
   stays disabled until you close a tab there.

### Video shortcuts

1. With playback off, search for Video in Shortcuts. Check that no video
   actions appear. Assign J to Next Image and save. Enable playback in
   Experimental and verify the conflict names both actions. Change one,
   save, quit and reopen with a clip that has audio and subtitles.
2. Replace Play/Pause with K. Cancel and check that Space still works.
   Repeat and save. Restart and try a clip with audio and subtitles.
   Hold K to pause once. Confirm Space still works on a GIF.
3. Remap seek, frame step, mute and subtitles. Hold each key. Only seek
   and step should repeat. Release Shift before a modified step key and
   check that stepping stops. Type the keys in Quick Search and check
   the clip stays put. Confirm Command+K or Ctrl+K still opens search.
4. Save with video off. Restore shortcut defaults, save, then enable video
   again. Check the custom video keys return. On a build without video
   support the rows should stay hidden even with playback saved as on.

## Settings

Use a disposable profile and a folder with enough images to scroll.

1. Open **Settings…** in an empty window, the gallery and image view.
   Try Command+, on macOS or Ctrl+, on Linux, also while editing a gallery
   search. Plain comma should still step a paused animation backward.
2. Switch between all categories at normal size and in 600 × 240 and
   320 × 260 windows at high display scale. Expect a fixed title above the
   controls and a stationary footer. The dialog should keep its size.
   Check the sidebar and the category list that replaces it in compact windows.
   Select **Shortcuts** at the end of the list and check that long labels fit.
   Tab and Shift+Tab should show focus in both themes. Scroll through
   Loading. Only the current category should scroll. Try 320 × 128, then
   shrink further. Enlarge the window and confirm your draft is intact.
3. Set Forward to 2 and Backward to 1. Check the strip and reset to zero.
   When the sidebar is visible, check that the edit count disappears after reset.
   Try an invalid count, switch categories and confirm **Check Loading**
   appears and Save stays disabled. Return to Loading, enter a valid count,
   click outside and expect the draft to remain. Open the Gallery size
   list and press Escape twice. The first press closes the list, the next
   discards the draft and returns focus. Verify no navigation, zoom,
   window movement or change to fullscreen or search. Repeat from the
   context menu with search focused. In a zoomed image, open Settings
   during a pan, release over the dialog and dismiss it. Wheel zoom should
   use the latest pointer position and moving the pointer alone should
   leave the image in place.
4. Save a new thumbnail size, counts and default folder order. Check that
   the current image and gallery position stay anchored. Switch to another
   window, then open a new one. Check the updated preferences and the next
   folder’s order. Confirm that a launch with `--sort` takes precedence.
5. Scroll partway through a gallery, then try each [spacing choice](usage.md#thumbnail-gallery).
   Check Cancel keeps the old spacing and Save updates the gaps. The same
   row should stay at the top, with the same column count and highlight.
   Check that the selection outline stays inside the image. Drag from just outside a thumbnail
   to move a floating window, then from just inside to offer the file.
   Repeat near a partial row, at fractional scale and in a narrow window.
   Check the saved spacing in a second window on focus and after restart.
6. Change the image budget. Verify the restart notice and repeat the
   [reduced image check](#reduced-images) before and after a full restart.
7. In both themes, toggle **Remember picker locations** by clicking its
   label and by tabbing to it and pressing Space. Check the focus outline,
   the thumb animation and the disabled state of **Clear both locations**
   when remembering is off. Repeat with reduced motion enabled and
   expect an immediate thumb change. Test **Cancel** and **Save** with
   a changed switch, then reopen Settings to verify the stored value.
   Check the same focus and toggle behavior for the hidden-files switch
   in the folder dialog and **Remember current image** in Saved Galleries.

### Appearance

1. On macOS and Wayland, start with a fresh profile. Check **Settings →
   Appearance → Auto** at launch and after a system appearance change.
   On Wayland, use a Settings portal that reports Light. Switch the desktop
   to Dark, back to Light and then to no preference with the viewer idle.
   Expect each change without input and Dark for no preference. Also check
   that Auto uses Dark when the portal is unavailable. In an isolated
   session, stop the portal while it reports Light and bring it back.
   Expect Dark while it is absent and Light again without restarting
   the viewer. With Auto and a light desktop, open **About PureViewer**.
   Check that both the viewer and About stay light. Change the desktop
   to Dark and back to Light with About open. Both windows should follow.
   Close About and repeat with **Open Folder**.
2. Select Light or Dark and try Cancel and Escape. Check that the old
   appearance remains. Save the choice, focus a second window, change
   the system appearance and restart. Expect the saved choice throughout.
   Save Auto again and check that it picks up the latest desktop choice.
3. In both appearances, inspect the empty prompt, recent images, menus
   and submenus, Settings, About links, tabs and the tab editor. Verify
   keyboard focus, selection and disabled controls stay distinguishable.
4. Over bright, dark, busy and transparent images, check search and filters,
   scrollbars, highlights, File Info, counts, refresh and sorting progress,
   copy notices, slow loads and broken files. Check that toggling appearance
   leaves image and thumbnail colors, zoom and transparency unchanged.
   Check transparent previews in recent images and both tab layouts.
   Repeat with a window opened with `--background '#2659BE'`.
5. Right-click an empty tab, the gallery and an image. In **Options**,
   check that **Appearance** comes after the existing toggles and before
   the Recent Images controls. Use the pointer and then arrows and Enter
   in a short window. The heading should never highlight. Each choice
   should scroll into view, apply immediately and match **Settings**.
   Focus a second window and restart to check the saved choice. Save
   **Auto** in Settings and verify that **Auto** stays checked in Options
   as the desktop switches between light and dark.

## Directory prefetch

Use separate disposable preferences for the baseline (zero counts), forward
only, backward only, and both counts enabled. See [preferences](usage.md#preferences)
for the file and settings. Use a directory with visibly distinct fixtures,
including a corrupt image. Launch with `--sort name` for repeatable order
and press Enter in the gallery to start each image-view check.

1. With zero counts, check first display, adjacent navigation, and the 150 ms
   cue on slow misses. Open an individual file and confirm navigation stays
   on demand even with prefetch enabled.
2. With prefetch enabled, wait for neighbors to decode, then navigate one
   step, reverse, and wrap both ways. Check that ready neighbors appear
   without a loading cue and the correct file remains current after rapid
   skips. A corrupt neighbor should disturb the display only when made current.
3. Drop a new directory during a slow decode, then repeat with the same
   directory. Open a cell after each drop. Verify that only the new
   session's current image appears.
4. Repeat with a tight budget and a raised budget without changing the
   counts. Check that foreground navigation stays usable when fewer
   neighbors fit. Record median and p95 input-to-display times, cache hits
   and misses, loading cues, process memory, and I/O where observable.
   Report local and mounted fixtures on each host and first and repeat
   passes separately.

## Reduced images

1. In a separate test profile, set `memory_budget_mib = 32` in
   [preferences](usage.md#preferences). Prepare a directory containing a
   4096 × 3072 baseline JPEG, a noninterlaced PNG of the same size, and a
   small reference image. Use distinct corners to make orientation visible.
2. Open the directory, select a large image and press Enter. Press `i`
   if File Info is hidden. For each large file, expect **Reduced**, smaller
   displayed dimensions and the original 4096 × 3072 dimensions.
   Check that the corners stay in place as you zoom
   and pan. The small image should have no reduction label.
3. Navigate quickly to the small image during loading. It should remain
   current. Restart with the default 512 MiB budget on a device that can
   display 4096 × 3072 textures. Both large images should now appear at full
   resolution without a reduction label.

## HEIC and HEIF

Run these checks on the default build and on macOS with `--no-default-features`.

1. Browse `tests/heic`. In the container and EXIF rotation fixtures,
   translucent red should appear above blue. In the two mirror fixtures,
   blue should appear on the left. The primary fixture should show red
   and blue even though the first still is green. Browse past invalid
   and oversized entries. See the [fixture notes](../tests/heic/README.md)
   for details.
2. Open one HEIC file from the command line, then drop another onto it.
   On Linux, also try a file-manager launch using the installed desktop
   entry. On macOS, use Finder to open a still in the default app bundle
   produced by `scripts/package-macos.sh`. Test the macOS build without
   default features from the command line and by dropping a file.
3. Compare representative portrait, mirrored, wide-gamut, and HDR
   photos with a platform viewer. Check orientation and record color
   or tone differences against the [documented limits](technical-notes.md#heic-and-heif).
4. On a Linux test setup with libheif installed but no HEVC decoder,
   open `tests/heic/portrait.heic` and check for the decoder error.

Repeat the following checks on both [Linux builds without HEIC](install.md#heic-on-linux).

1. Put `tests/images/red.png`, `tests/heic/split.heic` and a copy of the
   latter named `split.data` in a fresh directory. Browse and refresh it.
   Only the PNG should appear. Restore a saved HEIC-only filter and check
   the PNG stays visible and the Type menu omits HEIC.
2. Open all three paths explicitly. Check both stills explain how to
   enable HEIC and the PNG remains viewable. Open `tests/heic/invalid.heif`
   and check for a corrupt image error. Repeat with a copy of `split.heic`
   truncated to 370 bytes (metadata only) and 532 bytes (incomplete data).
3. Check `--help` and the installed desktop entry omit HEIC and HEIF.

## About PureViewer

1. Zoom and pan, then open **About PureViewer** from the image context
   menu. Check Suzume’s Bright Smile portrait, version, license, and credits.
   Compare the version with `pureviewer --version` and `pview --version`.
   Both commands should exit successfully without opening a window. On a
   development build, click the short ID and verify the full commit URL in
   your browser. Release builds should have no commit link.
   In light and dark themes, check that **Close** turns gray on hover.
   Resize to a short, narrow window. Use Tab and Shift+Tab
   through the links and **Close**. Focus should scroll into view, with a
   blue outline on **Close**. Press Enter there to return to the viewer.
2. Click the email address and paste it into a text editor. Verify that
   the project, contributors, issue form, and license links open in
   the default browser.
3. Try **Close**, Escape, and an outside click on separate openings.
   In each case, verify that the current image, zoom, and pan are preserved.
4. Open a gallery without a highlighted thumbnail and use a gap to open
   **About PureViewer**. Check that it shows the same dialog. Scroll the
   gallery, highlight a thumbnail and open About again using the arrow keys
   and Enter. Dismiss the dialog and check that the gallery keeps its
   scroll position and highlight.

## Installed command and desktop integration

1. Follow [installation](install.md) and try both `-h` and `--help` with
   `pview` and `pureviewer`. Expect identical multiline help on stdout,
   empty stderr, exit status 0 and no window. Try `--invalid`, `--sort`
   without a value and `-h photo.jpg`. For each error, expect a focused
   explanation, a valid example and a `pureviewer --help` hint on stderr.
   Check for empty stdout, exit status 1 and no window. Then use both
   commands to open a file with spaces and another with non-ASCII
   characters in its name.
2. On Gentoo, look for Suzume’s portrait beside **PureViewer** in **Open With**.
   Avoid choosing a default during the test. Launch a filename containing
   spaces from a directory with several images. Check that the selected
   image opens without a terminal and Right and Enter keep it in place.
   On Hyprland, `hyprctl clients` should report title `PureViewer`,
   class `pureviewer`, and native Wayland.
   Open each [detached dialog](technical-notes.md#wayland-window-rules)
   in turn. Compare its title and Hyprland class or Sway `app_id`
   (`swaymsg -t get_tree`) with the table. Click the blocked viewer to
   bring a dialog forward again and verify its class stays the same.
   Check that a shared border rule covers the viewer and all five dialogs.
   Dismiss the last dialog, then check that `q` closes the viewer.
3. On macOS, run `cargo run -- pureviewer.png`. Check the Dock icon and
   the **PureViewer** name in the active app menu.

## macOS disk image

1. On each matching Mac, [verify the checksum](install.md#build-a-macos-disk-image)
   and open the DMG. Check Suzume’s portrait and the Applications shortcut.
2. On a test system without an existing copy, drag PureViewer.app to
   Applications and eject the DMG. Double-click the installed app in Finder.
   Record any Gatekeeper message. If blocked, stop and report it.
3. Expect the empty prompt. Open an image with Command+O and check that
   the image appears. Quit and continue with the Finder checks using the
   installed app. Record the commit, architecture and macOS version.

## macOS menu bar

Use a fresh test profile and two synthetic folders with numbered still images
of different colors. Include a still image that is easy to recognize when
rotated. Open a second PureViewer window through Finder.

1. In an empty tab, a folder gallery and image view, verify that the menu
   bar shows **PureViewer**, **File**, **Edit**, **View**, **Go** and
   **Window** in that order. In the empty tab, check that rotation and image
   navigation are dimmed. In a gallery, check that zoom is dimmed. In image
   view, check that thumbnail sizing is dimmed. Repeat on a single-file
   tab and verify that folder refresh is dimmed. Open a context menu in
   each view and verify that it remains usable.
2. Open different collections in the two windows. Create an additional tab
   with **File → New Tab** in one window and with Command+T in the other.
   Each should add exactly one tab to the focused window. Open a folder in
   each new tab. Use **Window** to switch windows and select a tab. Check
   that the selected window and tab are marked. Set a different sort order
   in each tab and check the mark in **View → Sort By** after switching tabs.
3. In a folder with at least three images, compare **Go → Next Image**
   with Right from the same starting image. Each should advance by one
   image and leave the other window unchanged. In image view, compare
   **Zoom In** and **Zoom Out** with `+` and `-`. In the gallery, compare
   **Larger Thumbnails** and **Smaller Thumbnails** with the same keys.
   Each click or press should change the active view by one step.
4. Use **Edit → Find in Gallery…**, type a query containing `q`, `r`,
   `+`, `-` and `/`, and use the usual text shortcuts. Press Command+F
   while editing and check that the query stays intact. Press Down to
   move focus to the grid. In **Settings → Shortcuts**, set **Search
   Gallery** to Command+L only and save. Check that **Edit → Find in
   Gallery…** shows ⌘L and focuses the search field when clicked.
   Press Down to return to the grid. Reopen **Settings → Shortcuts**,
   clear the remaining shortcut and save. Check that the menu item shows
   no shortcut and still focuses the field. Press Down to return to the
   grid, then reopen **Settings → Shortcuts** and restore the original
   bindings. Repeat the typing check in the tab name editor. Check that
   text reaches the field without closing the window, rotating the image
   or resizing thumbnails. Open a picker with **File → Open File…** and,
   if the menu bar is available, check that **New Tab**
   and **Close Tab** are dimmed. Also run [Editing paths in macOS
   pickers](#editing-paths-in-macos-pickers) and [Tabs during native file
   and folder selection](#tabs-during-native-file-and-folder-selection).
5. In image view, copy a still image with **Edit → Copy Image** and paste
   it into an image editor. In a gallery, repeat with a loaded and
   highlighted still thumbnail. Check that Copy Image is dimmed when
   there is no copyable image.
6. In **File → Recent Images**, open an entry and verify it opens in the
   active tab. Clear the history and check both windows. Disable **Remember
   Recent Images**, view images in both windows and check that no recent
   filenames or paths appear in the submenu. Re-enable history and
   verify that it starts empty.
7. With exactly three tabs in the focused window, choose **File → Close
   Tab**, then press Command+W. Each action should close one tab.
   With one tab left, check that the item reads **Close Last Tab and
   Window** and closes only its window. Open a new window with multiple
   tabs and use **File → Close Window**.
   Check that all of its tabs close and the other window survives.
   With two fresh windows, choose **PureViewer → Quit PureViewer**
   and check that both windows close.

## macOS Finder windows

1. Note the default apps for an image and a folder. Follow the
   [bundle instructions](install.md#build-the-macos-app-bundle). Launch
   PureViewer.app without a selection and check the app menu name and
   empty prompt. Compare Suzume’s portrait in Finder at small and large
   icon sizes, in the Dock and in the Command+Tab app switcher. Check
   that the face stays recognizable. At small sizes, macOS supplies
   the rounded corners. At large sizes, check that the area outside
   the portrait is transparent. Open the picker with Command+O,
   cancel, then quit.
2. With the app closed, choose **Open With → PureViewer** for image A.
   Verify there is one window and no empty prompt. Repeat from a cold
   start with a folder, a multi-file selection and a mixed selection.
   Only the single folder should open in the gallery. Press Enter there
   before checking the [navigation rules](usage.md#open-files-and-directories),
   including order, first image and wrapping.
3. With a folder image open, advance, zoom and pan. Open B separately
   from Finder, navigate or drop a replacement into B and close it. Confirm the
   first window retained its image, zoom, pan and navigation position.
   Repeat with a corrupt B, while A loads and with A fullscreen.
4. Close the first window before B. Try both lowercase `q` and Command+W
   in fullscreen and windowed mode. Verify the survivor still responds,
   another Finder open works and the app exits after the final close.
   With two fresh windows, verify Command+Q quits both. Check that a
   separately launched terminal viewer stays open and Finder defaults
   are unchanged.

## Experimental video playback

Use a fresh profile and a trusted local folder with a PNG, an animated
GIF and short WebM, MP4, MKV and MOV clips. Include a clip with sound
and one with spaces and non-ASCII characters in its filename. Add an
empty file named `broken.mp4` to check error handling. Use a multitrack
clip with two audibly distinct embedded audio tracks and an embedded
subtitle cue at a known time. Use a clip without a default subtitle and
one with a later subtitle track marked as default.

Use a separate fresh profile on a [video-capable build](install.md#optional-video-support)
for the custom library check. Start with `PUREVIEWER_LIBMPV` unset. Check **Automatic lookup** and the trust notice.
Choose a trusted source build, cancel the picker on a second attempt and
confirm the path remains. Cancel Settings and reopen to verify the choice
was discarded. Choose again, save and confirm playback stays off. Enable
playback and relaunch from Finder or the desktop. Check a synthetic clip
and its gallery preview. Try an unavailable environment override and
check for recovery guidance. Unset the variable, select **Use automatic
lookup**, save and restart. Check that media picker locations are unchanged.
Switch to a fresh profile for the following checks.

1. With defaults, check that only images appear. In a default Linux
   build, **Settings → Experimental** should explain that playback is
   unavailable. Use a [supported build](install.md#optional-video-support)
   for the remaining checks. Select **Video playback** and cancel.
   Reopen Settings and confirm it is still off. Select it again, save
   and check that folders still show images only until you quit and
   relaunch PureViewer.
2. With [libmpv installed](install.md#optional-video-support), check
   that the gallery includes still video previews and images. At 128 and
   256 px in light and dark appearance, check the grid and file tiles in
   folder view. Each working clip should show a filmstrip with holes on
   both sides. Expect a play triangle on the animated GIF and no marker
   on the PNG. Open a clip and wait through a loop. It should start muted.
   Open `broken.mp4` and check for an error. Navigate back to a working clip.
3. Move the pointer and check the bar in a small window and fullscreen.
   Pause, drag to a different time and resume. Confirm the image stays in
   place and no extra mute notice appears. Move off the bar and wait
   two seconds. The bar and pointer should hide together. Check that
   Space pauses and resumes, J and L seek five seconds in each direction
   and M toggles sound without waking the pointer. In gallery search,
   type `j l m` and confirm all characters reach the search field.
   Close search. Try a short clip and one over an hour long. Check that
   elapsed time advances during playback, stops on pause and follows the
   target while dragging. The total should stay visible and unchanged.
   Cross a minute and an hour and check that the seek track stays put.
   A clip with unknown duration should show elapsed time alone. With
   **Tracks** visible, narrow the window and check that the total hides
   first, then the elapsed time. Try seeking, mute, volume and **Tracks**
   at each width where they appear.
   Open a longer clip, ideally with a visible clock.
   Pause near the beginning and look for the subtle timeline segment ahead
   of the playhead when read-ahead is available. Drag beyond that segment
   and hold. Check that the thumb follows the pointer and the segment stays
   at its previous position until the estimate updates or clears shortly
   after the seek. Seek forward and backward,
   including a jump well ahead in the clip, and check that the displayed
   frame matches each requested time and playback stays paused. Resume
   and check that playback continues from the new position. Hold J or L
   to repeat seeks. Click halfway along a trimmed MKV with a stale duration
   and check playback resumes near the middle of the clip.
   Try another seek immediately after dragging and check the last target
   wins without the slider jumping back.
4. Start a clip with continuous motion and sound. Confirm it starts
   muted. Toggle M several times and drag the volume slider. Check
   that the picture keeps moving and the timeline advances without
   jumping. On macOS with AVFoundation, listen for a prompt change
   in volume. Check that the system volume stays unchanged. Pause,
   mute and resume. Listen for sound leaking through on resume or
   when playback loops.
   With sound on, navigate to a clip without an audio track and try M
   and the volume slider. It should stay muted. Return to the first clip
   and check that sound is still on. Switch tabs and listen for leftover
   sound. A fresh tab and a fresh launch should both start muted.
5. Open a clip with one audio track and no subtitles. Check that the
   playback bar has no **Tracks** button. Open the multitrack clip and
   check that **Tracks** fits in the bar in a narrow window. Open it
   with the pointer and check that **Audio** marks the active track
   and **Subtitles** marks **Off**. Pause on a subtitle cue and choose
   the subtitle track. Let the bar hide and check that the plain cue
   appears at the bottom while playback stays paused. Choose **Off**
   using the keyboard and check that the cue clears. Press V twice to
   restore the subtitle and then turn it off, checking that playback
   stays paused. Choose the other audio track while paused, then resume
   and listen for the new track. Reopen the menu to confirm the check marks.
   Navigate to the clip with one audio track and no subtitles, then back.
   Check that the bar reflects each clip, the multitrack clip starts over
   with its default audio and subtitles off, and mute and volume follow
   the tab. Press V before choosing a subtitle and check that the first
   track turns on. Open the clip with a default subtitle and check that
   the marked track starts active. Select a different subtitle, then
   press V twice and confirm that it restores your selection. Try assigning V to
   **Next Image**. Check that the editor identifies **Toggle Subtitles**
   and blocks the conflict.
6. Check **Open Externally** with a known system association. Verify
   the intended file opens and the current selection stays in place.
7. Start a fresh process with `PUREVIEWER_LIBMPV` pointing to a missing
   absolute path. Check for an error on the clip and navigate to the PNG.
   Try selecting WebM, MP4, MKV and MOV separately and together in the
   gallery Type filter. Add PNG and check the mixed results.
   Disable video, save and restart. Confirm image-only browsing returns
   and those four choices disappear.

### Frame stepping

Use clips with visible frame numbers in each supported container, including
a variable-frame-rate clip and one with widely spaced keyframes.

1. With the pointer hidden during playback, press period. Check that the
   picture pauses, then tap comma and period to move one frame at a time.
   The pointer and bar should stay hidden. Hold each key, release and
   check that playback stays paused. Press Space to resume from that frame.
2. Pause again, seek with J, L and the timeline, then step in both
   directions. Check that comma stays on the first frame and that
   stepping past the last frame leaves playback paused, even if the
   clip loops back to the start. Navigate away while stepping
   backward near the end of the long clip. Check that browsing responds
   immediately and the next clip starts normally.
3. Type `,.` into gallery search and check that both characters appear.
   Try the keys with Settings open and check that the clip does not step.
   Recheck frame stepping and wrapping on an animated GIF.

Generate the synthetic decoder fixtures with FFmpeg. The short clips
have frames at 0, 80, 280, 320 and 480 ms. The longer clip has one keyframe.

```bash
fixture_dir=$(mktemp -d)
for ext in mp4 webm mkv mov; do
  codec=libx264
  if [ "$ext" = webm ]; then codec=libvpx-vp9; fi
  ffmpeg -v error -f lavfi -i testsrc2=s=320x180:r=25:d=0.52 \
    -vf "geq=lum='16+N*16':cb=128:cr=128,select='eq(n,0)+eq(n,2)+eq(n,7)+eq(n,8)+eq(n,12)'" \
    -fps_mode vfr -c:v "$codec" -g 250 "$fixture_dir/steps.$ext"
done
ffmpeg -v error -f lavfi -i testsrc2=s=1280x720:r=25:d=10 \
  -c:v libx264 -preset veryfast -g 250 -sc_threshold 0 "$fixture_dir/long.mp4"
ffmpeg -v error -f lavfi -i testsrc2=s=160x90:r=25:d=2 \
  -f lavfi -i sine=frequency=440:duration=2 \
  -c:v libx264 -c:a aac "$fixture_dir/tone.mkv"
PUREVIEWER_TEST_CLIPS="$fixture_dir" \
  cargo test --features video video_steps_follow_frame_boundaries -- --ignored
PUREVIEWER_TEST_CLIPS="$fixture_dir" \
  cargo test --features video video_interrupted_frame_step -- --ignored
```

### Opt-in embedded track decoder test

With ffmpeg and libmpv installed, generate a synthetic fixture from
the repository root and run the ignored decoder test.

```bash
fixture_dir=$(mktemp -d)
printf '1\n00:00:00,100 --> 00:00:04,000\nEmbedded caption\n' > "$fixture_dir/caption.srt"
ffmpeg -v error -f lavfi -i 'color=c=black:s=1280x720:r=25:d=5' \
  -f lavfi -i 'anullsrc=r=48000:cl=stereo' -i "$fixture_dir/caption.srt" \
  -map 0:v -map 1:a -map 1:a -map 2:s -t 5 \
  -c:v libx264 -c:a aac -c:s srt \
  -metadata:s:a:0 language=jpn -metadata:s:a:1 language=ita \
  -metadata:s:s:0 language=eng -disposition:s:0 0 "$fixture_dir/tracks.mkv"
ffmpeg -v error -i "$fixture_dir/tracks.mkv" -map 0 -map 0:s:0 -c copy \
  -disposition:s:0 0 -disposition:s:1 default "$fixture_dir/default-tracks.mkv"
PUREVIEWER_TEST_TRACKS="$fixture_dir/tracks.mkv" \
PUREVIEWER_TEST_DEFAULT_TRACKS="$fixture_dir/default-tracks.mkv" \
  cargo test --features video video_embedded_tracks -- --ignored
```

Omit `PUREVIEWER_TEST_DEFAULT_TRACKS` to skip the default-track check.
The two audio tracks are silent. Use the clip with audibly distinct
tracks described above for the manual listening check.

### Video resolution

In an unsupported build, check that the resolution option is absent.
In a supported build it should be checked by default and unavailable
until **Video playback** is selected. Use the following synthetic clips
for the automated and desktop checks.

```bash
fixture_dir=$(mktemp -d)
for size in 1920x1080 3840x2160 4608x1152; do
  ffmpeg -v error -f lavfi -i "testsrc2=s=${size}:r=24:d=8" \
    -c:v libx264 -preset ultrafast -crf 26 "$fixture_dir/$size.mp4"
done
ffmpeg -v error -f lavfi -i 'testsrc2=s=160x90:r=24:d=2' \
  -c:v libvpx-vp9 "$fixture_dir/bars.webm"
PUREVIEWER_TEST_CLIPS="$fixture_dir" cargo test --features video \
  video_resolution_ -- --ignored --test-threads=1
PUREVIEWER_TEST_CLIPS="$fixture_dir" cargo test --features video \
  gallery_distinguishes_video -- --ignored
PUREVIEWER_TEST_CLIPS="$fixture_dir" cargo test --features video \
  video_file_info -- --ignored
```

1. Enable video, save and restart. In File Info, check that the HD
   and 4K clips show 1280 × 720 and their original dimensions.
2. Clear the resolution limit, cancel and confirm the limit stays on.
   Repeat with Save. Quit and reopen. On hardware supporting 4096 px
   textures, expect 1920 × 1080 and 3840 × 2160 respectively. The wide
   clip should show 4096 × 1024 and its original dimensions. The small
   clip should stay at 160 × 90 in both modes.
3. Compare playback speed and memory use in both modes. Pause, seek,
   resume and switch repeatedly between clips and images. Check for
   lingering playback, growing memory use and delays in the controls.
   Confirm that gallery preview sizes remain unchanged.
4. Open a clip directly. Press `i` and compare **Modified** with its local
   filesystem time while playing and paused. Repeat the [File information](#file-information)
   date order and refresh checks with a photo and a clip. Check that `i`
   hides both the timestamp and dimensions.

## Animated thumbnails

Repeat on macOS and Gentoo with Hyprland. Mix at least six visible GIF,
animated WebP and APNG files, including both `.png` and `.apng`, a separate
poster, a finite loop, a 65-frame animation and a damaged later frame.
Include still PNG and WebP files and a subfolder with an animated cover.

1. With fresh settings, check **Settings → Gallery → Animated thumbnails**
   defaults to **Still**. Only animations should have play markers.
   Select **Visible**, **All** and **1 worker**, then Cancel. Expect still
   thumbnails. Reopen Settings and confirm **Visible** defaults to **4**
   previews and **4 workers**. Check the warning about CPU, memory and
   network use.
2. Save **Visible**. Try **2**, **8**, **16** and **All**. Count previews
   in grid order across formats. Damaged files and animations over the
   [preview limits](technical-notes.md#animated-thumbnails) should leave
   room for later cells. Check markers during playback and fallback.
   Repeat after filtering and in folder view. Folder covers stay still.
3. Cancel a change to **Limit large animations**, then turn it off and
   save. The 65-frame file should now play if memory allows. Re-enable
   the limit and check that it returns to a still. With **All**, try
   **1 worker** and **16 workers**. Expect the same eligible files to play.
   Check the limit in a narrow window, after focusing another window and
   after restarting. Upgrade a profile saved with GIF previews set to
   **Visible**, **All** and file limits off. Expect those choices to apply
   to all three formats on first launch.
4. Save **Hover** and move between files, gaps and controls. Save **Selected**
   and move the outline with the keyboard. In both modes **Preview limit**
   and **Parallel decoding** should disappear. **Limit large animations**
   should remain available and only the targeted file should play.
5. Scroll quickly, change tabs, minimize and refocus. Expect stills while
   inactive and fresh previews after settling. Replace a file and check
   that old frames disappear. Check that dragging uses the ordinary
   thumbnail. Finite loops should hold their final frame. Open a file
   during playback and confirm it starts at the first animation frame.
6. Try an APNG with brightly colored transparent pixels and a WebP with
   partial transparency. Reduce the thumbnails and check light and dark
   backgrounds for colored fringes during playback.
7. Check responsiveness on a network drive, GPU memory and fallback with
   a small image budget. Restore the budget and **Still**.

## Animation controls

Repeat on macOS and Gentoo with Hyprland. For GIF, WebP and APNG, use a still file, a finite
animation, a looping animation with partial transparent frames and a file
damaged after the first frame. Include both `.png` and `.apng` files, a
static PNG, and APNGs with and without a separate default image. Try the
file manager and the file picker. With a distinct poster, confirm the first
animation frame appears in thumbnails and on opening the image.

1. Open the gallery and check recent images after viewing the files.
   Only animations should have a contrasting play triangle at the top left.
   With **Animated thumbnails** set to **Still**, all thumbnails should stay still.
2. Open each valid animation. Check timing, disposal, transparency and
   the final frame after the encoded number of plays. Compare GIFs with
   missing, zero, 10 ms and 20 ms delays against the
   [GIF timing rules](technical-notes.md#animation-playback). Zoom, pan and rotate
   while playing. Check that the view stays in place. For WebP, check a
   two-play file and verify that a disposed rectangle returns to the
   encoded background color.
3. Exercise the [animation keys](usage.md#animation-controls) and context menu.
   Hold Comma and Period separately through a wrap. Release each key and
   confirm the frame stays paused, even after slow backward seeks. Check
   that opening and dismissing the menu, changing focus or navigating
   ends the hold. Hold Space and Home to verify each acts only once. The still image
   should have no playback menu items.
4. Open two windows, pause one and minimize the other. Check independent
   playback and suspension where reported. Navigate with arrows and Enter,
   return, drop a replacement and close during playback. Old frames should
   never replace a new image.
5. Check responsive navigation during a slow mounted read and after a
   damaged frame produces an error. Check memory during repeated loops.

## Keep a reference visible

Record the build SHA, OS and compositor version for each run. Follow
[the platform-specific controls](usage.md#keep-a-reference-visible).

1. Overlap a viewer showing an image, another showing a gallery and a
   text editor. Use a Finder window on macOS and separate launches on
   Wayland. Check ordinary overlap first. On Hyprland check that tiled
   windows lack the action, then float both. On other Wayland compositors
   confirm neither menu offers either action.
2. Open **Options** in the image menu. Check that the action appears
   only there and shows **Shift+T**. Enable it, switch to the editor and
   type. The chosen viewer should stay above the editor while the other can
   be covered. Text should reach the editor. Reopen both menus and
   confirm only the chosen viewer shows a checkmark. Repeat with the gallery.
   In a narrow window check that the label and shortcut stay readable.
   Hold Shift+T to toggle once, then release and press it again to undo.
   Type a capital T into gallery search and check the pin stays unchanged.
   Repeat with a menu or dialog open and confirm the shortcut has no effect.
3. Click without moving, deliberately drag the window, zoom and pan the
   image. Open and dismiss menus with the mouse and keyboard. Compare
   with the option off. Switch images and gallery modes, then drop a
   broken image and confirm you can still turn the option off.
4. Switch desktops. On macOS check the original Space and Mission Control.
   Enter fullscreen by menu, keyboard and native controls where available.
   Check the level and checkmark stay off after exit, including rapid
   changes or cancellation. Close the initial window before the Finder
   window, then open a fresh viewer and check normal ordering.
5. On Hyprland check visibility across workspaces, toggle the pin externally
   and verify the menu follows. Check fullscreen and return against the
   compositor's actual pin state. Switch focus during a request and verify
   the other viewer never changes. With disposable windows, switch workspaces
   during a request and record any workspace reassignment.
6. Disable the option and confirm ordinary overlap returns. On Hyprland
   check the viewer stays floating and stays on the workspace where you
   unpinned it.

## Desktop dialog and menu routing

1. Try a floating viewer in both themes. Open Settings, About, Open Folder,
   Add Folders and Custom Color. Drag each title, resize Settings and try
   native Close, Cancel and Escape. Check that closing a choice list keeps
   the Settings draft. Verify that only Save or Apply commits changes.
2. Click the viewer while About or Custom Color is active. The dialog should
   come forward without activating a thumbnail or opening another menu.
   Close it and check that viewer input resumes.
3. With File Info off, right-click a thumbnail, the empty part of the gallery
   and an empty tab. Check labels, glyphs, hints and mixed-script alignment
   on a fresh frame. Try the viewer edge and a screen corner at normal and
   high scale. Check Options, Back, About, Escape and an outside click.
   Navigate with the keyboard, then click a different row without moving
   the pointer. The clicked command should run once.
   In **Options**, click the **Appearance** heading. The menu should stay
   open. Arrow keys should skip the heading. Choose **Light** or **Dark**,
   check the new theme and the selection in Settings, then reopen the app
   and confirm the same choice is checked.
4. Drop an image from a second gallery onto the viewer. Verify the desktop
   menu can still extend past the viewer edge after the collection changes.
   On Wayland repeat with the [embedded fallback](install.md#build-from-source)
   and verify all commands remain reachable by scrolling.

## Signed macOS release images

1. Use the final images from [owner publication](install.md#owner-publication).
   Run `shasum -a 256 -c SHA256SUMS` in the final directory. Expect five
   successes. Check that the release tool verified both architectures,
   the stapled tickets and Gatekeeper for the mounted apps and DMGs.
2. On each available architecture, download the matching DMG from
   the draft in a browser. Keep quarantine and compare the download’s
   SHA-256 with the verified local manifest before opening it. Copy the
   app to a temporary folder. Open it from Finder and verify the
   icon, version and a local image. Keep the installed version and
   quarantine intact. Record missing hardware separately.
3. With a private profile, enable experimental playback, choose a trusted
   external libmpv of the same architecture and restart. Play a synthetic
   video and verify frames advance. Check that disabling playback and
   restarting restores image-only behavior.
