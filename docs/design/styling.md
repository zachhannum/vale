# Styling model

A style is an ordered list of rules. Each rule has a filter, a scale range, and one or more symbolizers (instructions that draw a feature). This is the QGIS rule-based model, and it lets one style serve all maps.

A filter is an expression on attributes, for example `population > 50000 and kind = 'city'`. Each symbolizer property can also be an expression, so the line width of a road can come from its class. The same expression language serves filters, style properties, label text, and the attribute table. `docs/EXPRESSIONS.md` has its grammar and its functions.

## Rules

A rule draws a feature when its filter matches and the scale denominator is in its range. The lower limit is in the range, and the upper limit is not. A blank limit means no limit. Each rule that matches draws the feature, in the order of the list. A hidden rule keeps its place and its settings, but it draws nothing in any view or export and has no legend entry. A legend keeps the name and the hidden flag of the entry of a hidden rule, so they come back when the rule shows again. A rename keeps the legend entries of the rule.

The project stores the style of each layer as JSON with a version number, together with the label settings of the layer.

A style can have a reference scale. At the reference scale, stroke widths, marker sizes, hatches, and symbol sizes are as the style gives them. At another scale, each size changes by the reference scale divided by the scale of the view, so symbols keep their size on the ground. A scatter keeps its spacing on the ground. Labels and the legend keep their sizes. A map frame uses the scale of the frame. The Style section has the field "Reference scale" and the button "Use current scale".

## Globe style and map styles

The style of a layer in the World workspace is the globe style. The globe and the flat view draw it. Each map holds a full style for each vector, raster, and image layer, with its own rules, filters, order, symbolizers, and mask. A change to the globe style does not change a map, and a change to a map does not change the globe or another map. A new map copies the globe style of each layer. A new layer copies its globe style into each map with no map style and into each map style. In the Layers tab of a selected frame, the layer panel changes the style of the layer in the map of the frame. "Copy style from…" replaces the globe style of a layer with a copy of its style in a map or a map style, in one undo step.

## Style section

The Style section of the panel of a vector layer lists the rules in draw order, with the first rule at the top. Each row has an eye that hides or shows the rule. "Add rule" adds a rule with the symbolizers of the last rule. A rule page has the filter, the scale range, the stroke, and the fill. A drag of a value redraws the map live and is one undo step.

- Stroke: color, width, and line type. A line rule has "Width from expression", with the stepper width as the fallback.
- Line type: solid, dashed, brush, taper, or flow. Only a line layer has taper and flow. In a PDF, a brush line is a raster image.
- Dashes: Dashed, Dotted, Dash-dot, Dash-dot-dot, or Custom. The field Lengths holds up to 16 lengths, dash first, as multiples of the line width. A dash of length 0 is a round dot. Ends are flat or round.
- Taper: narrow at the first vertex, with a start width in percent.
- Flow: a smallest width in percent and the row "Height layer".
- Marker (point layer): a shape (circle, square, diamond, triangle, star) or an SVG symbol.
- Fill: solid, hatch, cross-hatch, or none.
- SVG symbol: Symbol, size, rotation, a field for each, and a tint.
- Scatter (polygon layer): Symbol, size, spacing, size variation, rotation variation, and tint.

The filter has the segments Blocks and Code, which show one stored text. In Blocks, the filter is "Match all" or "Match any" of conditions and nested groups. The field menu also has Geometry measures (Area, Perimeter, Length, Vertices, Parts, Latitude, Longitude), and an area or length condition has a Unit, for example `area('mi2') > 10000`. Below the conditions, "Matches N of M features" has a meter.

A swipe to the right selects rules, as in the layer list of Procreate. The page of the selected rules, titled "N rules", sets one property in each selected rule and keeps the others, so a change of stroke color keeps the fill color of each class. A value that differs shows "Mixed". The desktop layout has the same controls in the layer panel and in the dock of the Atlas workspace.

## Raster and flow functions

The function `raster` reads the value of a raster layer under a feature. A point gets the interpolated value. A line or a polygon gets the mean, the lowest, or the highest value under it, and the mean is weighted by area on the sphere. A worker thread computes the values again after a stroke or an edit, and the map draws with the old values until then, so painting does not wait.

The function `flow` gives the area of land that drains through a line, in km², from a height layer. It uses the drainage of the live rivers on its own worker thread, so it works with the Rivers switch off. Each sample of the line snaps to a nearby river cell, because a hand-drawn line is never exactly on the valley floor. The toolbox operation "Orient lines downhill" reverses each line whose first vertex is lower than its last.

The Flow line type draws a river whose width grows with the drainage along the line. The style keeps the name of one height layer, and a missing name reads the first height layer. The downstream end is found from the area, so the vertex order does not matter. The area never gets smaller downstream, so a tributary is never wider than the river that it joins.

## Classify

"Classify…" opens the Classify form. "Replace rules" replaces all rules of the layer with one rule for each class, in one undo step. A field or an expression such as `area('km2')` gives the values.

- Numbers: Equal intervals, Quantiles, or Natural breaks, with 2 to 12 classes and round edges. "No value" takes features with no number.
- Text: one rule for each common value, at most 12, and "Other values" for the rest.
- Colors: a ramp from the "Color ramps" page, shared with raster layers, with "Reverse colors". A text value that matches a label of the ramp takes the color of the label.
- "Vary width" and "Vary size" step the stroke width or the point size across the classes.

On a polygon layer, "Neighbors differ" gives each polygon a color that no neighbor has, for political maps. Two polygons are neighbors if they share a border of some length within a tolerance, tested on the sphere, so small gaps in hand-drawn borders count and a shared corner does not. The coloring is DSatur, balanced by area, with 4 to 12 colors. The form saves the colors in the whole-number field `color_group` (or `color_group_2` on a name clash) and makes the rules "Color 1", "Color 2", and so on. The colors do not follow an edit. In a map frame, the rules go to the map, and the field goes to the layer. Otherwise, the form is off in a map frame.

## Expression editors

Each expression field (a rule filter, a label text or filter, the Classify Expression field) shows a result line below it for the selected feature, or else the first feature. Text that does not parse shows the message of the parser. The filter field of the attribute table is plain text.

The label text of a layer is an expression, as the text of a label class is. Blank text gives no labels. On iPad, the label text is a template of text and chips, with the segments Blocks and Code. A field is a chip, and a group holds text that shows only when its fields have a value, for example `'Pop ' || pop`. The popover of a field chip sets its format, which writes functions such as `round`, `format_number`, `upper`, and `coalesce`.

On iPad, a value is a field of tokens with the segments Blocks and Code. A field, a number, a text, an operator, and an `@` variable are chips, and a function is a block with a slot for each argument. The Cases block writes nested `if` calls. A part that does not parse shows as a red Code chip.

In the desktop layout, the label text and a value are token fields with an "Insert" menu and completion. A filter shows as a line of tokens, and a click opens the iPad filter editor in a popover.

## Masks

A style can have a mask (a region of the world that limits the style). The region is one of these:

- a value range of a raster layer, with an offset in points (the land of a height layer is the range from 0 up)
- the polygons of another polygon layer
- the world outside the markers of a point layer, with a gap in points

Each fill and each stroke has an "Apply mask" switch, on by default. A scatter always uses the mask, and a marker never does. The stroke of a polygon is its outline cut by the mask, so the mask edge gets no stroke. You draw a polity past the coast, and with a land mask its fill and border stop at the coast. A markers mask makes a river or a road stop short of each town.

A raster mask follows the raster as each view draws it, and its layer does not have to be visible. In a map frame and in an export, the masks are vector clip paths. The labeler gets the part of a polygon inside a raster or polygon mask if a fill applies the mask, so the label stays inside. Only a line layer or a polygon layer has a mask. The mask is part of the style, so each map has its own mask. If the layer of a mask goes, the mask goes.

## Symbolizers

The symbolizers must give enough artistic range that the output does not look like a survey map.

| Symbolizer | Options in version 1 |
| --- | --- |
| Stroke | Solid, dashed, dotted, dash-dot, textured brush, taper along the line, width from the drainage for rivers |
| Fill | Solid color, pattern, texture image, hatch lines |
| Edge effect | Coast lines repeated outward into water, inner shade along a border |
| Marker | Circle, square, diamond, triangle, or star, with a solid or hatched fill |
| Point symbol | SVG symbol with size and rotation from attributes |
| Scatter | Symbols spread inside a polygon, for forests and mountain ranges |
| Raster | Color ramp, smooth or stepped, opacity, blend mode, band lines, smoothing with its sizes and blend depth, hillshade |
| Image | Opacity, blend mode |

Textures and blend modes become raster images in PDF and SVG output. All other symbolizers stay vector.

## Symbols and scatter

A symbol is an SVG file that the user adds. The project file holds the SVG files, and a new project has no symbols. If a style names a missing symbol, the app draws a small dot. The size of a symbol is its longer side in points. The rotation is in degrees, clockwise from the top of the page. A symbol keeps the colors of its SVG file, and a tint replaces them. A label does not overlap a point symbol. Labels can overlap scatter symbols at a cost, so a city in a forest still gets its label.

The spacing of a scatter is the minimum distance between two symbol centers, in points. The scatter puts its symbols on a fixed multilevel grid on the ground, seeded by the feature ID and the cell, and the scale selects the level. A pan does not move a symbol, and a zoom adds or removes symbols but does not move one. The same polygon gives the same symbols after a reload, in each view, on each map, and in each export.
