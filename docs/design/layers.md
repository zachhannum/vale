# Layers on the globe

The world view is a globe in the orthographic projection, and you draw on it directly. All drawing tools work in sphere coordinates, so they also work in the flat view, in any of the ten projection presets.

Inside a layer, the globe draws rule by rule and symbolizer by symbolizer, as a map frame does, so the fills are below the strokes. An edge is the short great-circle arc between two positions. The outer ring of a polygon goes around the smaller of its two sides, whatever the order of the positions. A map frame draws the same edges as straight lines in longitude and latitude.

## Draw order

The globe and the flat view draw the checked collections of the globe workspace from the bottom of the stack to the top, and each collection in its own order. A layer in two checked collections draws once, at its place in the topmost collection that holds it. A hidden layer and an unchecked collection do not draw. Pick and the Snap panel use the same order. A map frame uses the stack of its map. The water and the ground are at the bottom.

Each layer has an opacity and a blend mode, one of the 12 modes of a raster layer. The defaults are 100 percent and Normal. They are part of the layer style, so a map can change them. A vector layer mixes with all that is drawn below it. A raster layer or an image layer mixes only with the raster layers and the image layers below it, up to the next vector layer. A vector layer draws as one group and then mixes, so two of its features at 50 percent do not get darker where they overlap.

The labels, the graticule, the outline, and the decorations draw on top.

## Levels of a vector layer

A large vector layer has simplified copies at four levels: 1 km, 4 km, 16 km, and 64 km on an Earth-size world. A level is an angle, so it fits a world of any size. The simplification keeps shared polygon edges, and simplified lines do not cross.

A view draws the coarsest ready level that is finer than one pixel. An edit rebuilds the copies of its layer only. Edits, snapping, the attribute table, pick, and export use the full geometry.

## Tiles of a vector layer

The globe and the flat view draw a large line or polygon layer with no mask and only fills and solid strokes from tiles. A tile is a picture of a part of a cube face, made by the map renderer. The whole view draws at one tile level. An edit renders again only the tiles near the changed points.

A layer whose meshes do not fit in the GPU buffer of the frame does not draw. Its row in the Layers panel shows "Too large to show". The layer stays in the project.

## Collections

A collection is a named, ordered stack of layers. A layer can be in more than one collection, and it is always in at least one. A view, such as the globe or a map, has a stack of collections.

World is the default collection. It cannot be renamed or deleted. A layer can be in other collections without World. When a layer leaves its last collection, or its last collection is deleted, it goes on top of World. Delete layer takes a layer out of each collection.

The globe workspace has a stack of checked collections. A check puts a collection on top. If no collection is checked, the panel says so. A delete that leaves no checked collection checks World.

Each map has its own stack of collections, and a new map has World alone. A map uses its collections live, so a layer that joins a collection shows in each map that has it. The layer switches of a map still turn a layer off in that map. A map always has at least one collection, and a delete that leaves it with none gives it World.

Each form that makes a layer has a Collection row: the plus menu of the Layers panel, the form of a new raster layer, and the page of an operation. The row starts on the top collection of the map on the globe, or else the topmost checked collection, or else World. Its picker can make a new collection, in the same undo step as the layer. The globe checks the collection of the new layer in the same step. A new layer goes on top of the layers of its kind in its collection.

Each change to a collection, to the checks of the globe, or to a stack is one undo step. An undo of Delete layer puts the layer back at its place in each collection.

The Layers panel shows each checked collection as a header row and the rows of its layers, top first. A layer that a higher collection already draws has a dim row with no controls. The project file keeps collapsed collections, and a collapse is not an undo step. A drag moves a layer in its collection or restacks the collections. The Layers tab of a map frame shows the collections of the map in the same way, and Remove there takes a collection out of the map, except the last.

The collection popover of the Layers panel has the sides Collections and Maps. Collections checks or clears each collection and has "New collection…", Rename, Delete, and "Manage collections". Maps shows a map on the globe or closes it. The popover of a map frame only adds or removes the collections of the map, because a map makes no collection. The Collections row in the panel of a layer puts the layer in collections or takes it out.

"Edit on globe" in the Frame tab, or a map on the Maps side, shows a map on the globe. The globe checks the collections of the map on top of its stack, in one undo step, and the view moves to the extent of the map. The views outline the extent of the frames and darken the ground outside it. A card with the name of the map and a close button is at the top of the canvas. Close puts back the checks and the stack from before, in one undo step.

On the desktop, the menu "Collections" of the layer list holds the popover content, and "Manage collections" opens a window.
