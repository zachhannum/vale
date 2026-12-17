# iPhone layout

The iPhone layout is the compact layout of the iPad, below 600 points, with these changes:

- In portrait, the tool column is the card of the tools at the bottom, as in the compact layout of the iPad.
- With a brush tool, one finger paints, and two fingers turn and zoom the globe. With Pan, one finger turns the globe. On a phone with Apple Pencil, such as iPhone Duo, the pen also paints, with pressure. With "Paint with finger" off, only the pen paints, and one finger turns the globe.
- A finger of a brush tool, the line tool, the polygon tool, or the point tool starts its stroke when it moves 10 points, when it holds for 0.3 seconds, or when it lifts. A second finger before that, or during the stroke, ends the stroke, and the two fingers turn and zoom the globe. The stroke has no pressure, and a finger with a force is also a finger.
- The Brush panel has no pressure settings.
- In the Atlas workspace, the page card is at the center of the page, below the top row, and the page is below it. Beside the rail, the page ends at the left of the rail. The result of the Measure tool is in a glass capsule at the left margin, below the page card. The panel of the selection is a sheet.
- The Attributes panel is a sheet. The form of a new point is a card directly below the top row, in place of the sheet, at the full width inside the margins. Its title is "New" and the name of the layer in the singular, and its title row has Cancel and Add. Cancel removes the point. After Cancel or Add, the sheet shows only its title row. The card ends 96 points above the keyboard, and a card with more fields scrolls. If the new point is under the card or under the keyboard, the globe turns, so the point is between them.
- In landscape, the width is 600 points or more, so the phone has the tool column and the dock at the right edge. The Brush panel holds the sliders, and the column scrolls.

The safe area of the iPhone is larger than the bands of the iPad. In portrait, it leaves out the top 59 points and the bottom 34 points.

## iPhone Duo

iPhone Duo has an outer screen and an inner screen. Both render at a pixel ratio of 3. The inner screen renders 2007 by 2853 pixels, and the system scales the picture down to the 1878 by 2670 pixels of the screen.

| Screen | Pose | Size in points | Safe area: top, right, bottom, left |
|---|---|---|---|
| Outer | Portrait | 466 × 678 | 0, 84, 34, 0 |
| Outer | Landscape | 678 × 466 | 0, 0, 34, 84 |
| Inner | Portrait | 669 × 951 | 0, 0, 34, 0 |
| Inner | Landscape | 951 × 669 | 0, 0, 34, 0 |

A visible status bar adds to the safe area. On the outer screen and on the inner screen in landscape, the status bar is a side column, 84 points wide. The column is at the right edge on the outer screen in portrait and on the inner screen in landscape. It is at the left edge on the outer screen in landscape. On the inner screen in portrait, the status bar is a band of 82 points at the top. The app hides the status bar. On the inner screen, the column and the band are then not in the safe area. On the outer screen, the safe area leaves out the column, because the outer camera is at its top. The layout uses the column, and it keeps out of the region of the camera only.

The device opens like a book, so the outer screen in portrait is one half of the inner screen in landscape. The hinge is vertical on the inner screen in landscape and horizontal in portrait. When the device is partially folded, the system reserves a folding region along the hinge, and the region divides the inner screen into two parts.

On iPhone Duo, Vale keeps the layout of its width in each pose, with the top row at the top. The panes of the dock stay as they are when the device folds, and they show again when it opens. The outer screen in portrait is 466 points wide, so it has the iPhone layout with the rail. The outer screen in landscape and the inner screen in both orientations have the medium layout of the iPad, with the tool column at the left edge and the dock at the right edge. In Split View, each app has one half of the inner screen in landscape, so Vale is 475 points wide and has the iPhone layout with the rail. The app takes the bottom left corner of the inner screen to be its own corner, and its right edge to be the middle of the screen.

The outer camera is in a top corner of the outer screen, and the system reserves a region around it. The app gets the region from the system. On the outer screen in portrait, the camera is at the top right, in the column of the rail. The rail ends 8 points below the region, and the card of the actions ends at the left of the column. The left edge is the hinge, where the corners of the display are almost square, so the sheet beside the rail has a corner of 6 points at the bottom left. On the outer screen in landscape, the camera is at the top left, so the card of the world menu starts at the right of the region. No other part moves.

The parts of the layout keep out of the folding region, so a fold changes the layout only a little:

- In landscape, the canvas is the left part, and the dock is in the right part. The dock is at most as wide as the right part. A wider dock gets narrower during the fold, and it gets its width back when the device opens flat.
- In portrait, the top row and the dock are in the upper part. The dock ends above the folding region, and panes that do not fit join as tabs. The tool column has a gap at the folding region: a cell or a control that is in the region moves below it. If the tool column still does not fit, it ends above the gap and scrolls.
- A page of the Atlas workspace opens, and a double tap fits it, in one part of the canvas. That is the left part in landscape and the upper part in portrait.
- If a card, a menu, or a popover crosses the folding region, it moves to the side of its control. If it does not fit there, it gets shorter. A card at the center of the screen, such as a form, is at the center of the left part in landscape and of the upper part in portrait.
- The globe and the flat map do not move.
