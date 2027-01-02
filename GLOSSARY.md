# PureViewer

PureViewer is an image viewer for opening and inspecting local images.

## Language

**Current image**:
The image selected for viewing. Moving to the previous or next image changes the **current image**.
_Avoid_: Active file, selected photo

**Cursor-centered zoom**:
A change in magnification that keeps the same point of the **current image** under the pointer.
_Avoid_: Mouse zoom, focus zoom

**Pan**:
A change in the position of the **current image** within the window that preserves its magnification.
_Avoid_: Scroll, move file

**Single-image mode**:
Viewing one explicitly opened file. Other images in the same directory are outside the viewing session.
_Avoid_: File mode

**Directory mode**:
Viewing an ordered collection from one explicitly opened directory, one
**current image** at a time. It includes direct children by default and
eligible descendants when launched with recursive browsing.
_Avoid_: Gallery mode, slideshow

**Recursive browsing**:
An opt-in traversal of explicitly opened directories and their eligible
descendants. A single directory opens in **directory mode**. Multiple paths
form a **selection**.

**Selection**:
An ordered collection made from multiple explicitly opened files or
directories. Directories contribute eligible images in place. Repeated
paths in the initial selection remain separate occurrences. **Add Files…**
and **Add Folders…** skip paths already in the tab.

**Collection tab**:
One place in a window for a collection or an empty prompt. Each tab
keeps its own selection, order, gallery search, scroll position and
image view. Only the active tab is visible. Tabs last until closed.

**Unloaded tab**:
A restored **collection tab** whose sources have not been opened yet.
Switching to it starts loading. A tab that has already loaded stays
loaded when another tab becomes active.

**Gallery**:
A grid of thumbnails for the images already in a viewing session.
Thumbnails are still by default. GIF, animated WebP and APNG files can
play as **animated thumbnails** in the grid.
Each occurrence has its own cell. Opening the highlighted cell shows the
**current image** in image view.

**Folder view**:
A per-tab view of the **gallery** that groups matching occurrences by path.
A folder tile counts all matches below that folder. A file tile represents
one occurrence directly in the current folder.

**Gallery search** filters the **gallery** to matching occurrences in the
current order. Opening a match keeps the same results for navigation
in image view.

**Fit mode**:
A view in which the entire **current image** is centered at the largest size that fits the window while preserving its aspect ratio. The image may be enlarged or reduced.
_Avoid_: Auto zoom

**Actual size**:
A magnification at which one image pixel corresponds to one physical display pixel.
_Avoid_: Original window size

**Error placeholder**:
A broken-image symbol and a short explanation shown in place of an image that cannot be displayed.
_Avoid_: Error dialog
