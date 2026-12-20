# iPhone layout

The iPhone layout is the compact layout of the iPad, below 600 points wide, with these changes:

- In portrait, the tool column is the card of the tools at the bottom.
- "Paint with finger" is on at first. On a phone with Apple Pencil, such as iPhone Duo, the pen also paints, with pressure.
- A second finger before or during a finger stroke ends it, and the two fingers turn and zoom the globe. A finger stroke has no pressure, and the Brush panel has no pressure settings.
- The selection panel, the Attributes panel, and the panel "Fit heightmap" are sheets.
- The form of a new point is a card below the top row, titled "New" and the layer name, with Cancel and Add. Cancel removes the point. The globe turns so the point shows between the card and the keyboard.
- In landscape, the width is 600 points or more, so the phone has the tool column and the dock.

The Files app shows the local folder as "On My iPhone > Vale", and the app names it "On this iPhone".

## iPhone Duo

iPhone Duo has an outer screen and an inner screen. It opens like a book, so the outer screen in portrait is one half of the inner screen in landscape.

| Screen | Pose | Size in points | Safe area: top, right, bottom, left |
|---|---|---|---|
| Outer | Portrait | 466 × 678 | 0, 84, 34, 0 |
| Outer | Landscape | 678 × 466 | 0, 0, 34, 84 |
| Inner | Portrait | 669 × 951 | 0, 0, 34, 0 |
| Inner | Landscape | 951 × 669 | 0, 0, 34, 0 |

The app hides the status bar. On the outer screen, the safe area leaves out the side column of the status bar, because the outer camera is at its top. The layout uses that column and keeps out of the camera region only.

Vale keeps the layout of its width in each pose:

- The outer screen in portrait is 466 points wide, so it has the iPhone layout with the rail. The rail sits in the column of the camera and ends below the camera region.
- The outer screen in landscape and the inner screen in both orientations have the iPad layout, with the tool column and the dock.
- In Split View, Vale has half of the inner screen, so it has the iPhone layout with the rail.

On the inner screen in landscape and on the outer screen in landscape, the dock has room for one pane, so the panels open as tabs.

When the device is partly folded, the system reserves a folding region along the hinge. The parts of the layout keep out of it, so a fold changes the layout only a little:

- In landscape, the canvas is the left part, and the dock is in the right part. A dock wider than the right part gets narrower during the fold.
- In portrait, the top row and the dock are in the upper part. Panes that do not fit join as tabs. The tool column has a gap at the folding region.
- A page of the Atlas workspace opens and fits in one part: the left part in landscape, the upper part in portrait.
- A card, menu, or popover that crosses the folding region moves to the side of its control, or gets shorter. A centered card, such as a form, centers in the left or upper part.
- The globe and the flat map do not move.
