# Worlds and projections

A world is a sphere with one radius. All stored geometry is longitude and latitude in degrees on that sphere. In PROJ terms the world is `+proj=longlat +R=<radius>`.

## New world

A new world starts from a form with a name, a radius, and display units. The radius presets are Earth (6,371 km), Mars (3,389.5 km), and the Moon (1,737.4 km), and a free value is 100 km to 100,000 km. The world properties show the same fields, and a change there applies at once. A change of the radius does not change the longitude and the latitude of a feature.

The display units are kilometers or miles, for distances on the ground such as the brush size and the radius. The file holds the radius in kilometers. A raster value shows in the unit of its layer.

A new world is a new project file, named after the world, in the folder of the open project. With two projects folders, the form has the row "Location", with "iCloud Drive" and "On this iPad".

## Projections

A projection is a PROJ string plus a name, so the app needs no projection math of its own. A map stores its projection as a PROJ string with no radius. The app reads the string back into one of ten presets with its center, standard parallels, and an oblique aspect, and it adds the radius of the world when it builds the projection. A custom projection is a preset that you edit and save under a name, and the project keeps it as a named PROJ string.

The Projection tab of a frame lists the presets and the custom projections and edits the center, the standard parallels, and the rotation. An oblique aspect (a projection tilted so that its center line follows the region) uses the PROJ `ob_tran` wrapper.

## Map from region

The row "Map from region" in the Atlas workspace opens the globe, and you drag a box with a pen or a mouse. The region is the range of longitude and latitude of the places in the box. It goes the shorter way around the globe, and a pole in the box gives all longitudes. The app suggests a projection, puts the map in a new frame on the open page with the region in view, and opens the Projection tab. The map and the frame do not keep the region.

The ground width is the width in degrees of longitude times the cosine of the middle latitude. The first row that matches wins.

| Region | Rule | Suggested projection | PROJ name |
| --- | --- | --- | --- |
| Globe view | The box holds the whole disc of the globe. | Orthographic, centered on the view | ortho |
| Whole world | At least 270 degrees of longitude and 120 degrees of latitude. | Equal Earth | eqearth |
| Polar region | All latitudes at least 60 degrees north or south, or a pole and all latitudes at least 45 degrees on its side. | Polar stereographic | stere |
| Region on the equator | Between 30 S and 30 N, and wider than tall. | Mercator | merc |
| Hemisphere or continent | At least 60 degrees of latitude or of ground width. | Lambert azimuthal equal-area, centered on the region | laea |
| Region taller than wide | More degrees of latitude than of ground width. | Transverse Mercator | tmerc |
| Large mid-latitude region | At least 25 degrees of ground width. | Albers equal-area conic | aea |
| Mid-latitude region, wider than tall | All other regions. | Lambert conformal conic | lcc |

The center of the projection is the center of the region, or the pole for a region with a pole. The conic projections have their standard parallels at one sixth and five sixths of the latitude range. The Projection tab shows the reason for the suggestion one time, and the file does not keep it.

## Distortion

The Projection tab shows distortion while you edit.

- The switch "Tissot circles" draws circles that are equal on the sphere, on a grid over the map.
- The Distortion table gives the scale error and the area error at the four corners and the center of the frame, relative to the scale on the standard lines.

A scale bar and a scale value in a text box are correct only where the projection keeps scale. The app measures both at the frame center.

## Graticule

The sphere crate makes graticule lines on the sphere and sends them through the same pipeline as features. The graticule belongs to the map frame, which holds its switch, interval, color, and width. The interval follows the scale of the frame, or you set it by hand.

The edge labels sit where each line meets the frame edge, in degrees, minutes, and seconds, or in decimal degrees. The meridians and the parallels each have a set of labels with its own switch, text, and placement. The map labels keep clear of the edge labels.

The globe and the flat view show a graticule as a view option, and that graticule is not in an export.
