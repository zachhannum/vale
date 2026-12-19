# vale-terrain

The heightmap of Vale and its brushes.

## Pictures of the sea floor modes

This command paints the Ocean ridge mode with seed 7 at the scale of the app and saves `target/sea-look/ridge-7.png`:

```sh
cargo run --release -p vale-terrain --example sea_look -- ridge 7
```

The painted floor is on the left, and a GEBCO region at the same cell size is on the right. The modes are `abyssal`, `seamounts`, `ridge`, `plateau`, `scarp`, `trench`, `backarc`, `hotspot`, and `margin`. The mode `backarc` is the Trench mode with its back-arc basin on, next to the Mariana Trough. The mode `chain` is the Hotspot track mode with its reefs on, along a stroke of 2,550 km, next to the Hawaiian Ridge from Kure Atoll to the Big Island, with cells of 6 km. `SEA_LOOK_FLOOR` sets the depth of the floor of the modes `hotspot` and `chain` in meters, `SEA_LOOK_UNEVEN` makes that floor uneven, and `SEA_LOOK_FLAT_AGE` makes their chains non-age-progressive, `SEA_LOOK_CHAIN_AGE` sets the age of such a chain in millions of years, and `SEA_LOOK_SPACING` sets their Spacing. The modes `islandchain`, `islandnear`, and `islandclose` are the Island chain mode along a curved stroke of 2,200 km, next to the Lesser Sunda Islands: the whole chain with cells of 6 km, the middle of the chain with cells of 1.4 km, and the highest peak with cells of 463 m. The mode `islandarc` is the Island chain mode with a Land setting of 90 percent along a long arc, next to Japan, with cells of 6 km. If a GEBCO region does not download, its side of the picture is gray. The mode `all` paints each mode. To look at one place up close, set `SEA_LOOK_AT` to the place in kilometers east and north of the middle and the cell size in meters, for example `SEA_LOOK_AT=-640,205,700`. The seed is 0 if you do not give one.

The scale of the app is a world radius of 6,371 km and a face of 8,192 texels. Each mode has the default settings of the app. The Margin mode paints along the outer edge of a shelf. The Trench mode has its arc on, and its stroke is an arc of a circle of 1,500 km over abyssal hills and seamounts on the incoming plate. The hills are painted along arcs that follow the trench.

The command uses `curl` to fetch each GEBCO region that is not in `target/gebco/look` yet. The Ocean ridge mode and the Seamounts mode take a few minutes each.

## Pictures of the geomorphological transport

The module `transport` is a prototype of the stochastic geomorphological transport of McDonald and Cordonnier (2026). Water, sediment, and the velocity of the water move as Monte Carlo samples along streamlines, and the model erodes and deposits with them. It has no UI.

This command runs 1000 steps on a window of 512 cells of 30 m for seeds 1, 2, and 3, and prints the time of a step on the GPU:

```sh
DISPLAY=:99 cargo run --release -p vale-terrain --features gpu --example transport_look -- 1 2 3
```

The pictures go to `target/transport-look`. The ground is a range above a plain that falls to the south edge. Variables of the form `TRANSPORT_<FIELD>` change a field of `TransportParams`, and the top of `examples/transport_look.rs` lists the other variables.

These commands make the pictures of a real braided river, the Tasman River in New Zealand, and of a real meandering river, the Mississippi River near Greenville, from the Copernicus GLO-30 DEM at the same cell size:

```sh
TRANSPORT_SHADE=12 TRANSPORT_REAL=-43.86,170.15 cargo run --release -p vale-terrain --features gpu --example transport_look
TRANSPORT_REAL=33.35,-91.15 cargo run --release -p vale-terrain --features gpu --example transport_look
```

The command uses `curl` to fetch each tile that is not in `target/copernicus` yet.
