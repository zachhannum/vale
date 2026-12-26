# Labeling engine

The labeler is a standalone library, `vale-labeler`. It takes page-space geometry, label classes, and obstacles, and it returns placed glyph runs. It depends on no other Vale crate. It is the main differentiator, and it has its own tests.

`vale-labeler-demo` is the regression test of the labeler. It has its own GeoJSON reader and three hand-written projections as a fixed test input: Equal Earth, Lambert azimuthal equal-area, and Lambert conformal conic. It renders Natural Earth data through the display list of `vale-render` and compares the images with approved reference images. Real data has harder label problems than most fantasy maps. The app uses PROJ through `vale-sphere`.

Clean-room has a strict meaning here. The design comes from published research and from the public description of Maplex behavior in Esri documentation. No one on the project reads Esri code or decompiles Esri software. The starting points are Imhof's rules for name placement (1975) and the label placement study by Christensen, Marks, and Shieber (1995).

The engine supports these placements.

| Feature type | Placements |
| --- | --- |
| Point | Positions around the symbol in a preference order, or centered on it, at an offset that can grow to a largest offset, at an angle for each label, with an optional leader line |
| Line | Curved, straight, horizontal, or perpendicular text, above, below, or centered, at the best position or at a distance from an end, with repeats on long lines |
| Polygon | Text that curves along the long axis of the shape and spreads its letters, or a horizontal label at the visual center |
| Graticule | Polygon text along the parallel with the most room, with spread letters, and point and horizontal polygon text that follows the parallels |
| Polygon too small for its label | Label outside the shape with a leader line, or a smaller font step |
| Graticule and frame edge | Text at the frame edge, aligned to the line |

Placement runs in five steps.

1. Generate candidates. Each feature gets a list of possible positions from its label class.
2. Score. Each candidate gets a cost from position preference, curvature, distance from the feature, and overlap with obstacles.
3. Place by priority. The engine places the best candidate of each feature in priority order and skips candidates that collide.
4. Improve. A local search moves and swaps labels to lower the total cost. The search uses a fixed seed, so the same input always gives the same output.
5. Fall back. For each label that does not fit, the engine tries the fallbacks of its class in order.

The engine returns each unplaced label with a reason, for example "Ambiguous". The app lists them, so no label goes missing in silence. Each placed label tells which fallback placed it.

## Fallbacks

A label class lists its fallbacks in order, and each fallback starts again from the label of the class: Smaller font, Narrow letters, Stacked lines, Abbreviation, Truncation, and Leader line. Smaller font and Narrow letters step down to the limits of the class. Stacked lines break the text at the separators of the class. Abbreviation replaces whole words from the list of the class, for example "Mt." for "Mount". Truncation is always the last fallback that changes the text. A leader line moves a point label farther out, or puts a polygon label in a zone outside the shape, and it does not cross a symbol or a hard obstacle. A line label has no stacked lines and no leader line.

## Obstacles and masks

An obstacle is a point, a line, or a polygon in page space, with a weight from free to forbidden. A label cannot overlap a forbidden obstacle, and it pays the weight of each other obstacle that it overlaps. A polygon has one weight for its inside and one for its outline, so a label can cross a forest fill but not a border. Each feature of a visible vector layer is an obstacle for the labels of other features. By default, a point symbol is forbidden, a line has a small weight, and a polygon is free. A background class places its labels first, and other classes can cover them. A "never remove" class places each label that has a candidate.

A label class can mask layers. In a map frame, the mask of a label (its glyphs and a band around them) cuts the masked layers, so a road stops short of a label that crosses it. In a PDF, the mask is a vector clip path.

Labels with spread letters interleave with labels that cross them: each slides by up to one letter pitch so that a gap of one holds the letters of the other.

Manual control is part of the design and not a repair tool. You can pin a label, move it, select a different candidate, or exclude it. A pinned label becomes a fixed obstacle.

## Lines

The library takes its fonts through Parley and measures real glyph outlines. Collision tests use one box per glyph on curved text, so curved labels pack tightly. Curved text follows a parallel copy of the line, so the letter spacing stays the same in a bend. A class sets the position (best, or a distance from an end), the side, the curve limit, the letter spread limit, an overrun past the ends, and a minimum length. Lines of a class with the same text that meet end to end get one label, so a river drawn in pieces gets one label.

## Polygons

A polygon label uses only the visible part of the polygon, and it stays inside the frame and the outline of the map, so it does not pass the horizon of a globe. A long, thin shape gets a label curved along its long axis, with spread letters. Another shape gets a horizontal label at the visual center, the point farthest from the edge. A class ranks nine zones inside and eight zones outside, sets the leader line of a label outside, and sets whether a label can cover holes, repeats on a large polygon, or labels each part.

## Points

A point class ranks the eight positions around the symbol, and a position not in the list is blocked. In a crowded place, the label moves out from the preferred offset to the largest offset, at a higher cost. A class can center the label on the point instead. The caller can give an angle for each point, and the positions turn with it. A label that is nearer to another point than to its own point is ambiguous, and a class option removes ambiguous positions.

## Graticule

The caller gives the graticule as lines of latitude in page space, each from west to east. Text that follows the graticule uses a copy of the nearest parallel, so it curves on a conic map. The text turns a half turn where it reads upside down, unless the class turns this off.

## Fonts

The labels use the fonts of the system, and the app ships Noto Sans as the default font. A label style names a font family, and the project file holds only that name. On iPad, the font picker is the font picker of the system. On Android, a card with a search field lists the fonts that the project names, and then the fonts of the system. If the device has no font of that family, the labels use Noto Sans, and the layer panel shows a warning that names both fonts. PDF export embeds a subset of each font.
