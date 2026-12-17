# Desktop layout

The desktop layout has the workspaces, the tools, and the panels of the iPad layout, with controls for a mouse, a pen tablet, and a keyboard. The app draws all of its UI on macOS, Windows, and Linux. Only the window buttons and the place of the menus change with the platform. The mockups in `docs/mockups/desktop` show the layout.

The canvas fills the window, and the rest of the UI is above it:

- The title bar is clear. It holds the window buttons, the button of the left dock, the world menu, the switch between World and Atlas, and the button of the right dock. The world menu shows the name of the world. It holds the commands of the worlds menu of the iPad, each with its key: the list of the worlds, "New world…" (⌘N), "World properties…" (⌘I), Save (⌘S), "All worlds" (⇧⌘O), "Open world…" (⌘O), and "Export…" (⌘E). "Open world…" opens a sheet with the list of the worlds.
- The left dock holds the Layers panel. In the Atlas workspace, it holds the Pages panel.
- The buttons of the header of an iPad panel are at the right end of the tab strip of the panel. The Layers panel has the add button with the menu of the new layers, and the collections button with the collection popover. The menu and the cards of a raster style open beside the panel.
- The arrow of a layer row opens the page of the layer in the Layers panel, as on the iPad. A back row at the top of the page holds the back button, the title, and the group buttons of the page. A click with Command, or Control on Windows and Linux, selects a layer row, as a swipe to the right does on the iPad.
- In the Atlas workspace, the right dock holds the Frame panel. While the Frame panel is alone in its stack, its tabs Frame, Projection, Layers, and Labels are the tabs of the stack.
- The right dock holds the panel of the active tool at the top, and the Attributes panel below it. The Attributes panel folds while a brush is the tool, and it opens when you select a feature.
- The attribute table opens in a bottom dock between the side docks. It has a tab for each vector layer, a filter field, and the switch between All and Selected.
- The rail at the left edge of the canvas holds the tools.
- The view control at the lower right of the canvas holds Globe or Flat, View, zoom out, and zoom in. View opens the View popover with the Graticule switch. In the flat view, the popover also holds Projection, Recenter, and "Reset view", as on the iPad. In the Atlas workspace, the view control holds zoom out and zoom in.

The rail works as the tool column of the iPad. From the top, it holds the tool cells, a divider, the control cells of the active tool, the pinned sliders, a divider, undo, and redo. Undo and redo are on the rail because a pen user often has no keyboard. You can drag the rail by its edge to another edge of the canvas. At the top edge or the bottom edge, the pinned sliders lie flat.

- The brush cell shows the profile of the current mode. A click on the cell opens the mode list at the right of the rail. The list shows the recent modes, a search field, and the groups Sculpt, Land, and Sea floor. Each mode has a profile icon.
- The control cells are the controls of the tool column of the iPad. For example, the Mountains mode has the area cell, and the Select tool has Add, "Delete selection", "Merge…", and "Subtract". A map frame of the Atlas workspace has Fit map.
- A cell that cannot act now is dim. A cell shows its name and its key in a tooltip.
- The panel of a tool holds all of its settings. A pin after the label of a slider puts the slider on the rail, as on the iPad. The map and the scale of a map frame are at the top of its Frame panel.

You can drag the tab of a panel to another dock, into the tabs of another panel, to a split of a dock, or over the canvas, where the panel floats. During the drag, each target shows, and the target under the pointer is lit.

The layout shows only the information that you need at the moment:

- The eye of a layer shows on a hidden layer as a crossed eye, on the active layer, and on the row under the pointer.
- The layer list has no feature counts and no search field.
- The canvas has no readout of the position, no zoom percentage, and no scale bar.
- The window shows no file size and no save state. Export is in the world menu. A save that fails shows a banner below the title bar.

The look of the layout follows these rules:

- The app has two themes. Stone is dark: a warm gray, with a sage accent. Fog is light: a warm off-white, with an ink accent.
- The UI font is Instrument Sans, and numbers use its tabular figures. The names of realms and seas on the maps use Instrument Serif italic.
- The controls are neutral. The accent marks only the active tool, a selection, and a switch that is on.
- All the UI floats over the canvas, so all of it is Liquid Glass, from the glass shader of `vale-shell`, as on the iPad: the docks, the controls of the title bar, the rail, the view control, the menus, and the popovers. The controls at the left of the title bar share one capsule of glass, and the button of the right dock has its own. In the Fog theme, the band of tone of the shader is about 0.82 + 0.14v, in place of 0.16 + 0.19v.
- The globe, the flat map, and the pages are opaque, so their colors stay true. The canvas runs under the docks and the title bar.
- A slider is the slider of the iPad: a capsule track filled up to the value, with a round knob inside the track. The value is in a field at the right, and a click on the value lets you type. On the desktop, the track is 22 px high. On the rail, a slider stands up, with its value above the track and its name below it.

The corners are concentric, from the corner of the window inward. A surface inside another surface has the outer radius less its inset:

- On macOS 26, a window with a toolbar has corners of about 26 points, so the app window has a toolbar. On Linux, the app draws its window with corners of 26 px. Windows rounds a window by about 8 px, so there the docks are rounder than the window.
- The docks, the rail, the view control, the mode list, and the menus are 6 px from the window edges and from each other. Their radius is 20 px. The rail is 40 px wide and the view control is 40 px high, so their ends are half circles.
- The groups in a dock are 8 px in, with a radius of 12 px.
- The left dock is 280 px wide, and the right dock is 300 px wide.
- A row, a menu item, and a button show their highlight while the pointer is over them. An action of a panel, such as "Add rule", is a row with its name in the accent color.
- Each control and each highlight is a capsule: tabs, rows of lists and tables, cells, fields, buttons, and menu items. A menu has 6 px of padding, and its items are 28 px high, with 10 px of padding at the sides. The item under the pointer has a capsule highlight.
- A container has the same inset on each side, so that the cells at its ends are concentric with it.
- Only the paper and the thumbnails of pages have small corners.

These rules apply to the input and the commands:

- Each tool and each action shows its name and its key in a tooltip, and the menus show the keys too.
- The keys of the World tools are R for Raise, F for Lower, S for Smooth, E for Flatten, L for Line, P for Point, V for Select, A for Vertex, and H for Pan. B opens the panel of the brush. The keys of the Atlas tools are F for Frame, V for Select, A for Vertex, H for Pan, and T for Label. In both workspaces, M selects Measure. While Measure is on, Return closes the path, and Esc clears the path. While Select is on in the World workspace, Delete and Backspace delete the selection, and Esc clears it. While Select is on in the Atlas workspace and no frame is entered, Delete and Backspace delete the selected frame or item, and Esc clears the selected frame or item, and then the selected features. While a frame is entered, Esc exits the frame, and Delete and Backspace do nothing. While Vertex is on, Delete and Backspace delete the selected vertices, and Esc clears them. In a map frame of the Atlas workspace, ] and [ go to the next and the previous label, Return pins a label, and Delete hides it.
- A form, for example "New world", "New raster layer", "Export", or "Export layer", is a sheet of the window. As on the iPad, the sheet does not dim the window, and a click outside it does nothing. A new feature shows in the Attributes panel, and the canvas takes the next click.
- The left mouse button and the pen paint. The middle button, the right button, or Space with the left button turns the globe, and the wheel zooms. The brush outline follows the pointer and a hovering pen.
- On macOS, the menus are also in the menu bar of the system. On Windows and Linux, the menu button at the left of the title bar opens them, and the window buttons are at the right. The shortcuts use Ctrl in place of Command.

The start screen has an inset sidebar and a grid of the worlds. The sidebar holds Recent, "On this Mac" or "On this computer", iCloud Drive on macOS, and "Open file…". The grid shows the globe of each world with its name. Above the grid are a search field and "New world…". The menu of a world holds "Open", "Rename…", "Duplicate", "Show in Finder", and "Delete…".
