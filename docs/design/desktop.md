# Desktop layout

The desktop layout has the workspaces, the tools, and the panels of the iPad layout, with controls for a mouse, a pen tablet, and a keyboard. The app draws all of its UI on macOS, Windows, and Linux. Only the window buttons and the place of the menus change with the platform. The mockups in `docs/mockups/desktop` show the layout.

The canvas fills the window, and the rest of the UI floats above it:

- The title bar holds the window buttons, the left dock button, the world menu, the switch between World and Atlas, and the right dock button. The world menu holds the commands of the iPad worlds menu, each with its key: "New world…" (⌘N), "World properties…" (⌘I), Save (⌘S), "All worlds" (⇧⌘O), "Open world…" (⌘O), and "Export…" (⌘E).
- The left dock holds the Layers panel, or the Pages panel in the Atlas workspace.
- The right dock holds the panel of the active tool, and the Attributes panel below it. The Attributes panel folds while a brush is the tool, and it opens when you select a feature. In the Atlas workspace, it holds the Frame panel, with the tabs Frame, Projection, Layers, and Labels.
- The bottom dock holds the attribute table, with a tab for each vector layer, a filter field, and the switch between All and Selected.
- The rail at the left edge of the canvas holds the tools.
- The view control at the lower right holds Globe or Flat, View, zoom out, and zoom in. View opens the View popover of the iPad.

A click with Command or Ctrl selects a layer row, as a swipe to the right does on the iPad. A right-click on a layer row opens a menu with "Rename layer" and "Delete layer", in place of the swipe to the left. A click on a layer row gives the focus to the layer list, and a click in another place takes it away. While the list has the focus, Delete or Backspace deletes the selected rows, or the selected layer if no row is selected. Each delete is one undo step.

The rail works as the tool column of the iPad. From the top, it holds the tool cells, a divider, the control cells of the active tool, the pinned sliders, a divider, undo, and redo. Undo and redo are on the rail because a pen user often has no keyboard. You can drag the rail to another edge of the canvas.

- The brush cell opens the mode list, with recent modes, a search field, and the groups Sculpt, Land, and Sea floor.
- The panel of a tool holds all of its settings, and a pin on a slider puts it on the rail.
- "Brush settings" and B open the Tool panel. Measure of the Atlas workspace has a Tool panel too.
- A cell that opens a list opens it beside the rail, for example "Merge…", Selectable, and the polygon mode. The card of a held stroke is at the bottom of the canvas.
- A right click on Snap opens the Snap panel beside the Tool panel.
- "Toolbox" in the Tools menu opens the Toolbox panel beside Layers.

You can drag the tab of a panel to another dock, into another panel, to a split, or over the canvas, where it floats.

The layout shows only the information that you need at the moment:

- The layer list has no feature counts and no search field. The eye of a layer shows only on a hidden layer, the active layer, and the row under the pointer.
- The canvas has no position readout, no zoom percentage, and no scale bar.
- The window shows no file size and no save state. A save that fails shows a banner.

The look of the layout follows these rules:

- The app has two themes. Stone is dark: a warm gray, with a sage accent. Fog is light: a warm off-white, with an ink accent.
- The UI font is Instrument Sans. Map names of realms and seas use Instrument Serif italic.
- The controls are neutral. The accent marks only the active tool, a selection, and a switch that is on.
- All the UI is the glass of the iPad. The globe, the flat map, and the pages are opaque, so their colors stay true.
- The corners are concentric, from the corner of the window inward. Each control and each highlight is a capsule.

These rules apply to the input and the commands:

- Each tool and each action shows its name and its key in a tooltip.
- World tool keys: R Raise, F Lower, S Smooth, E Flatten, L Line, P Point, V Select, A Vertex, H Pan, M Measure, and B for the Tool panel. Atlas tool keys: F Frame, V Select, A Vertex, H Pan, T Label, and M Measure.
- Delete deletes the selection of the current tool, and Esc clears it or exits an entered frame. In Measure, Return closes the path. In a map frame, ] and [ step through the labels, Return pins a label, and Delete hides it.
- A form is a sheet of the window, as on the iPad.
- The left mouse button and the pen paint. The middle button, the right button, or Space with the left button turns the globe, and the wheel zooms. The brush outline follows the pointer and a hovering pen.
- On macOS, the menus are also in the menu bar of the system. On Windows and Linux, a menu button at the left of the title bar opens them, the window buttons are at the right, and the shortcuts use Ctrl in place of Command.

The start screen has a sidebar (Recent, "On this Mac" or "On this computer", iCloud Drive on macOS, and "Open file…") and a grid of the worlds with a search field and "New world…".
