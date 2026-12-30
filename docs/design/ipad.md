# iPad layout and pen input

## Pen and iPad

The drawing tools are designed for a pen: pressure, hover preview of the brush, and palm rejection. The pen is a graphics tablet on the desktop and Apple Pencil on iPad.

The shell is egui on all platforms. The core crates have no UI dependency, so all platforms share them.

On iPad, winit gives only 120 pen samples per second, with no hover and no tilt. Thus a UIKit gesture recognizer reads the pen below egui: the coalesced touches (240 samples per second), the tilt, and the hover. It does not take the touches from winit. The canvas reads the pen from the recognizer, egui handles the pen only on the panels, and fingers come through egui. While the pen is down, each other touch is a palm.

egui-winit gives the egui pointer to the first touch on the screen. A palm can touch the screen before the pen, so on iPad the pen takes the pointer from a finger or a palm. Thus one pen tap on a button clicks it while a hand rests on the screen.

A double tap or a squeeze of the Apple Pencil switches between the current tool and the last tool, and each brush mode counts as a tool. The app follows the Pencil setting of the system. With "Switch between current tool and eraser", the switch goes to the opposite mode where one exists, for example Raise and Lower, or Add and Subtract of the area cell.

Each tool and each brush mode keeps its own settings. The pressure settings and the snap settings are shared. The app keeps the tool settings, the current tool, and the brush mode in `tools.txt`, in the folder of the app state, not in the project file. The snap targets of each layer are in the project file.

iPad is an equal platform. The iPad layout is its own design, with a full-screen canvas, a dock of panels, and touch-size controls. It is not the desktop layout made smaller. iPhone uses the same layout, with the changes in `iphone.md`. The app hides the status bar.

The chrome floats over the canvas as round cards at the sides. The layout has these places:

- The top row holds the world menu at the left end and the actions at the right end. The world menu has the Worlds button (a folder icon) and the workspace switch: a globe for World and a book for Atlas. The actions are Undo, Redo, a divider, the Panels button, and the Dock button.
- The left side holds the tool column.
- The right side holds the dock and the Panels menu.
- The lower left holds the readout, below the tool column. In the Atlas workspace, the page card is there.

The readout holds the View button and a scale bar. The View popover has Globe or Flat, the Graticule switch, the Rock overlay switch if the active layer has rock layers, the legend and "Overlay settings" while the overlay shows, and in the flat view "Projection", "Recenter", and "Reset view". "Overlay settings" and "Projection" open a card beside the popover, and a second tap on the row closes it. On a narrow screen, the card takes the place of the popover, and its first row goes back. A touch outside closes only the card, and the next one closes the popover. The page card of the Atlas workspace holds the previous page, "Page N of M", the next page, and the Measure result.

Each card, menu, popover, form, bubble, and banner is glass, after Liquid Glass. The glass has no fill. It shows all content below it with a light blur and a refracting rim, darkened into a band of gray so that light text reads over any canvas. The glass uses a patched copy of `egui-wgpu`: at a marker of each card, a Vale hook copies the frame drawn so far, and the card draws the copy through its shader.

The corners follow one system of concentric radii. A shape inside another has the radius of the outer shape less the space between them. A control of touch height is a capsule.

These rules apply to the layout:

- Each control is at least 44 by 44 points.
- No control is in the top band or the bottom band of the system, or outside a larger safe area.
- Below 600 points wide, the layout is compact. The workspace switch is one menu button with World, Atlas, and "Worlds…". The dock is a sheet. The readout becomes small capsules at the left margin, below the world menu, and the View button moves to the top row. The top row has no Dock button.
- Below 450 points wide, the tool column is one card at the bottom of the screen, with a row of tool controls above a row of tool cells. A slider there is a bare track. Sliders that do not fit go to the Brush panel.
- From 450 to 599 points wide, the tool column is the rail: a capsule at the bottom right. From the top it holds the controls of the tool, a divider, and the tool cells, so the tool cells never move.
- In the compact layout, a popover, menu, or card stays inside the safe area, below the top row, clear of the rail and the card of the tools.

The tool column:

- From the top, it holds the tool cells, a divider, and the controls of the active tool. A hold on a cell shows its name. A tap on a disabled cell shows the reason in the same place for three seconds, for example "Select a height layer" The reason names the step that turns the cell on. One check gives the state of each cell and its reason.
- The World workspace has six tool cells: Sculpt, Terrain, Vector, Select, Pan, and Measure. They are the same for each layer selection.
- The Atlas workspace has seven tool cells: Frame, Furniture, Select, Vertex, Pan, Move, and Measure. Pan is the default. The Frame cell lists the Frame tool and "Map from region". The Furniture cell lists Text, Legend, Color key, Scale bar, and North arrow. The top row adds no frames and no furniture.
- The controls of a tool are vertical sliders and cells. In a short window, the sliders lose their labels, then move to the Brush panel. The Brush button is the last control, with Deselect above it while features are selected. A hold on Snap opens the Snap panel.

The brush modes are in two cells. The Sculpt cell holds the modes that shape the ground directly: Raise, Lower, Smooth, Flatten, Paint, Warp, Push, and Noise. The Terrain cell holds the modes that need heights in meters, in three sections:

- Land: Mountains, Range, Folds, Tilt, Uplift, Basin, Island, Compress, Land, and Coastline.
- Erosion: Erode, Carve, Ridge, Deposit, Weather, Shape, and Terrace.
- Sea floor: Margin, Ocean ridge, Abyssal hills, Trench, Plateau, Scarp, Seamounts, Hotspot track, and Island chain.

A cell with modes shows the icon of its current or last mode. A tap chooses that mode, and a hold opens the list of modes.

The Vector cell holds the tools of the active vector layer and works like the brush cells. A line layer has Line, Vertex, and Split. A polygon layer has Polygon, Polygon brush, Vertex, and Split. A point layer has Point alone, so its cell has no list. With no visible vector layer selected, the cell is disabled. When you select a vector layer of another kind, the tool stays if the new kind has it, and else the drawing tool of the new kind becomes the tool.

Each control shows only while the tool can use it:

- The brush has the two strip sliders of its mode. Each mode has a default pair, for example Size and Strength for Raise.
- Land, Mountains, Island, Compress, Tilt, and Basin have the area cell above the strip sliders, with Add and Subtract, and in Basin also River.
- Line: Smoothing, Snap, Reshape, and Fit. Polygon: the mode cell, Smoothing, Snap, and Reshape. Polygon brush: the mode cell, Smoothing, and Size. Split: Smoothing and Snap. Point: Snap.
- Vertex: Snap, "Move shared vertices", "Delete vertex", and "Smooth vertices".
- Select: Selectable, Add, "Delete selection", "Merge…", and "Subtract".
- Measure: Snap and "Clear path". The Measure cell is always enabled. Pan has no controls.
- Cross section: while the rock overlay shows, each tool of the World workspace has the "Cross section" cell. While Cross section is the tool, "Clear line" follows it.

A pin on a slider of the Brush panel puts the slider in the strip. The strip holds two sliders, and a new pin replaces the last pin. "Reset pins" gives back the default pair. The Brush panel stays open when you change tools.

The brush paints the active raster layer. If there is no layer, or the active layer is not a visible raster layer, the Sculpt and Terrain cells are disabled and the tool is Pan. If the active raster layer is not a height layer, the Terrain cell is disabled. On a raster layer with a unit other than `m`, the modes that move ground are disabled.

Touch and pen:

- The pen paints. One finger turns the globe, and two fingers zoom it.
- A tap and then a drag zooms. A double tap zooms in, and a double tap of two fingers zooms out.
- A tap of two fingers is undo, and a tap of three fingers is redo.
- The switch "Paint with finger" in the Brush panel makes one finger paint, and two fingers turn and zoom. It is on at first on a phone and on an Android tablet, and off on an iPad.

Controls:

- A setting that you judge by eye is a slider, for example size, flow, or opacity. A setting that is a quantity is a stepper, for example a height in meters, a width in points, a count, or the seed.
- A touch on a slider track does not move it. A drag moves the value by the distance of the drag, and a bubble shows the value.
- A tap on the value of a slider or stepper opens a keypad in a card beside the panel. The typed value is clamped to the range.
- While a keypad is open, a physical keyboard types in its field. Delete removes the last character, Return is Done, and Escape closes the keypad with no change.

Colors:

- A color of a vector style or of the atlas has an alpha, from 0 to 100 %, and its hex field takes `RRGGBB` or `RRGGBBAA`. The colors of raster bands, contour lines, the hillshade, and the paper are opaque.
- The alpha of a stroke applies one time to the whole stroke, so an overlap is not darker. The dabs of a brush stroke build up first, and then the alpha applies.
- The picker page opens in a card at the left of the dock where the shorter side of the screen is at least 700 points, and else in place of the panel contents. Its eyedropper picks the pixel that you see.

Each list of rows has the same gestures, and only those that its data supports. A swipe to the right selects a row. While rows are selected, the header has "Select all", the actions of the list, and "Deselect all". A swipe to the left shows Rename and Delete. A hold lifts the row to reorder it.

The plus button of the Layers panel opens the menu of new layers: the Collection row, the section "New" with "Lines", "Points", "Polygons", and "Raster…", and the section "Import" of `import.md`.

The menu of the worlds lists the recent worlds, then "New world…", "World properties", "Save", "All worlds", "Settings…", "Export…", and "About Vale". A tap on a world saves the open world and opens the other. The recent worlds are the last opened worlds, and then the worlds with the newest change. The menu shows as many of them as fit on the screen, from two to eight, and "All worlds" shows the others. If the other rows do not fit, the menu scrolls. The form of a new world sets the radius from 1,000 km to 20,000 km, and a typed radius can be outside those limits. The start screen is a grid of project cards, with "Rename…", "Duplicate", and "Delete…" on each. A button beside "New world…" opens the Settings page. A form is a card near the top of the screen, so the keyboard does not cover it. "About Vale" opens the About card, with the app icon, the name, the version, the build number, the commit, "Copy version", and "Share log…". "Share log…" opens the share sheet with the log file and the newest trace. On Android, the card also has "Show files", which opens the projects folder in the file browser of the system.

### Dock and Panels menu

The dock is one card at the right side. It holds the open panes in one column, with a resize bar below each pane. A pane holds one or more panels as tabs. Two panes are never side by side. With no pane open, the dock is not there.

Each pane has a header with its tabs, a chevron, and the action of its panel. A row that opens a page, such as the page of a layer, shows the page in the same pane with a back row. A feature with a switch and settings of its own, such as the graticule of a frame, has one row that shows On or Off and opens its page.

These rules apply to the dock:

- A panel that opens goes into a new pane at the bottom if each pane keeps a header and five rows, and a folded pane keeps its header. Else the panel opens as a tab of the last pane. A pane stays open until you close it, with its place, height, and tabs. A tap on the canvas closes no pane.
- A long press on a tab opens "Close", "Collapse pane" or "Expand pane", and "Move to new pane". A tap on the open tab or the chevron folds the pane.
- A selection opens one pane at most, and it never closes a pane. It does not change the tab that shows, does not show a hidden dock, and does not open a panel that you closed. Only the tile of a closed panel opens it again.
- A drag of the bar sets the height of a pane, up to its content. A drag of a header moves the pane, and a drag of a tab moves it to another pane or to a new pane.
- If the panes do not fit, they get shorter and scroll, down to a header and two rows. Past that, the last panes join the last pane that fits as tabs, until there is room.
- The handle "Dock width" on the left edge sets the width, from 300 to 520 points. The default is 340 points.
- The dock collapses off the right edge and keeps its layout. The Dock button or a swipe to the right on a header collapses it, and a grip at the edge brings it back.
- The dock floats over the canvas, and the globe does not move with it. A page fits at the left of a default-width dock.
- Each workspace has its own dock. The file `panels.txt`, in the folder of the app state, keeps the layout of each dock and the panels that you closed. The project file does not hold them.

The Panels button opens the Panels menu. It has a tile for each panel of the workspace, and a tinted tile is an open panel. A tap on a tile opens, fronts, or closes the panel. "Close all" closes each pane. "Reset layout" closes each pane, restores the defaults, and forgets the closed panels.

The World workspace has the tiles Layers, Attributes, Toolbox, Brush, and Snap. The panel "Fit heightmap" of `import.md` has no tile. It opens when a fit starts and goes when the fit ends. The Atlas workspace has the group Selection, with Properties, Projection, Layers, and Labels, and the group Atlas, with Pages, Attributes, Brush, and Snap. The section "Maps and the atlas" of `atlas.md` gives the panels of the Atlas workspace.

On a compact screen, the dock is the sheet. The sheet shows the panels of all panes as one row of tabs, one panel at a time. Below 450 points, the sheet grows out of the card of the tools, which stays as its footer. The panes of the dock stay as they are, so a wider screen shows them again.

## Motion

The chrome moves on springs, as iPadOS moves its controls. A spring that gets a new target keeps its velocity. There are three springs: Snappy for the dock, the sheet, the panes, and the rows, Bouncy for menus, popovers, and thumbs, and Press for a control under a finger. A menu, popover, or form grows out of its control. A form does not dim the screen, and a touch outside it does nothing. The globe, the flat view, the pen strokes, and the map frames do not move on springs.

When Reduce Motion is on, each value goes to its target at once. Headless renders and the tests do the same.

The text of the UI follows the system setting Larger Text, up to the first accessibility size, because the panels have a fixed width. The text of the maps and the pages does not change. If the label of a row and its control do not fit on one line, the control goes on a line below the label, at the full width. A slider needs a track of at least 96 points, and its value field grows with the text. A grid of tiles, such as the Panels menu or the Toolbox, has fewer columns if a name does not fit in a tile. A capsule of the canvas gets taller to hold its text.
