# Worlds and projections

A world is a sphere with one radius, and all stored geometry is longitude and latitude in degrees on that sphere. In PROJ terms the world is `+proj=longlat +R=<radius>`.

A new world starts from a form with a name, a radius, and display units. The form has the radius presets Earth (6,371 km), Mars (3,389.5 km), and the Moon (1,737.4 km), and it takes a free value from 100 km to 100,000 km. The world properties show the same fields, and a change there applies at once. A change of the radius does not change the longitude and the latitude of a feature.

The display units are kilometers or miles. They apply to a distance on the ground: the brush size, the unit of a new scale bar, and the radius. A distance below one kilometer shows in meters, and a distance below one mile shows in feet. The project file holds the radius in kilometers for each choice. A value of a raster layer shows in the unit of that layer.

A projection in the app is a PROJ string plus a name. A custom projection is a preset that you edit and save, so the app needs no projection math of its own.

You can make a map from a region on the globe. In the Atlas workspace, the row "Map from region" opens the globe. On iPad, the row is in the list of the Frame cell. On the desktop, it is in the Add menu. There, a pen or a mouse drags a box, and a finger turns the globe. The region is the range of longitude and latitude of the places in the box. It goes the shorter way around the globe, and a pole in the box gives all longitudes. The app then suggests a projection from the shape and latitude of the region. It puts the map in a new frame on the open page, with the region in view, and the frame opens on the Projection tab. The map and the frame do not keep the region.

In the table, the ground width is the width in degrees of longitude times the cosine of the middle latitude. The first row that matches wins.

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

The center of the projection is the center of the region, and a region with a pole has its center on the pole. For the two conic projections, the app sets the standard parallels at one sixth and five sixths of the latitude range. That is a common rule that keeps scale error low across the region. The Projection tab of the new frame shows the reason for the suggestion in one line. The line shows one time. It goes away when the Projection tab of the frame closes or when the projection changes, and it does not come back. The project file does not keep the reason.

The projection editor exposes the parameters that matter: center, standard parallels, and rotation. An oblique aspect (a projection tilted so that its center line follows the region) uses the PROJ `ob_tran` wrapper.

The editor shows distortion while you edit. It draws Tissot circles (equal circles on the sphere that show local stretch after projection) and prints the scale error at the corners of the frame.

The circles are equal on the sphere. They sit on a grid on the part of the frame that the map covers, and the largest circle fits in its cell of the grid. A circle across a cut of the map, or around a pole that the map draws as a line, does not show. The circles show while the Projection tab is the tab of the frame that you look at, and its switch "Tissot circles" is on. On iPad, that is the panel of the frame that you touched last, and its pane is open. The Distortion table of the tab gives the scale error and the area error at the four corners and at the center of the frame. An error is relative to the scale of the frame, which the projection has on its standard lines. The scale error uses the scale factor that differs most from 1. A place off the map shows a dash.

On iPad, each parameter is a slider. A drag changes the map at once, so each frame of the map redraws during the drag.

The sphere crate generates graticule lines on the sphere and sends them through the same pipeline as features. The graticule belongs to the map frame. The frame turns it on or off, and it holds its interval, its color, and its width. The interval follows the scale of the frame, or you set it by hand. The labels sit where each line meets the frame edge. The frame sets their format: degrees, minutes, and seconds, or decimal degrees. The meridians and the parallels each have a set of labels, and each set has its own switch, text, and placement. The text is the font, the style, the size, the color, and the halo. The placement is inside or outside the edge, the offset from the edge, the orientation, and the sides that have labels. A label lies along its line or is level on the page, and it reads from left to right. An edge of a polygon frame is on the side that it faces. A label that overlaps another label, or is not on its side of the edge, does not show, so the labels at a corner do not overlap. The map labels keep clear of the edge labels inside the frame. The globe and the flat view show a graticule as a view option, and that graticule is not in an export.

A scale bar and a scale value in a text box are correct only where the projection keeps scale. The app measures both at the frame center.

A new world is a new project file, and the app opens it. The file of the old world stays as it is. The name of the file is the name of the world, with a number if a file has that name. The file goes to the folder of the open project file. With no project file, a new world has no file. If the app has two projects folders, the form of a new world has the row "Location", with the choices "iCloud Drive" and "On this iPad". The file goes to the folder of that choice, and the form keeps the last choice. A device with iCloud Drive starts with it. In the iPad layout, the row also shows with one folder, and it then has one choice.

A map stores its projection as a PROJ string with no radius. The app reads the string back into one of ten presets with its center, standard parallels, and an oblique aspect, and it adds the radius of the world when it builds the projection. The project keeps custom projections as named PROJ strings. The Projection tab of a frame lists the presets and the custom projections, edits the parameters, and saves the projection under a name.
