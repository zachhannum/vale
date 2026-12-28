# Vale development

This document describes how to build, test, and debug Vale.

## Headless use

These commands need no window. They write files under `target/app/`.

```sh
cargo run --release -p vale-app -- --screenshot target/app/ui.png --size 1440x900 --report
cargo run --release -p vale-app -- --screenshot target/app/map.png --map-only --projection orthographic --center 20,30
cargo run --release -p vale-app -- --export target/app/map.pdf
cargo run --release -p vale-app -- --export target/app/map.png --pixel-ratio 2
cargo run --release -p vale-app -- --project path/to/world.gpkg --export-atlas target/app/atlas.pdf
cargo run --release -p vale-app -- --project path/to/world.gpkg --export-page 2 target/app/page-2.pdf
cargo run --release -p vale-app -- --probe 25,25
cargo run --release -p vale-app -- --report
cargo run --release -p vale-app -- --stroke-test --face-size 8192
cargo run --release -p vale-app -- --zoom-test --import-heightmap path/to/height.png
cargo run --release -p vale-app -- --project path/to/world.gpkg --export-heightmap target/app/world.tif
```

`--screenshot` draws the full UI in the globe workspace. `--layout desktop` is the default, `--layout plain` draws the plain desktop layout, and `--layout pad` draws the iPad layout. With the desktop layout, `--theme stone` or `--theme fog` sets the theme, and `--platform mac`, `--platform win`, or `--platform linux` sets the window frame and the menus. In that layout, `--panel brush`, `--panel layers`, `--panel toolbox`, or `--panel attributes` opens a panel in a pane of the dock, and each `--panel` gets its own pane. `--tabs layers,toolbox` opens the panels as the tabs of one pane, `--dock-width 460` sets the width of the dock in points, and `--dock-hidden` collapses the dock off the right edge, and `--fold-pane 2` folds the second pane of the dock to its header. With `--workspace atlas`, these flags also take `properties`, `projection`, `labels`, and `pages`. `--frame 1` selects the first map frame of the open page, and it opens Properties if no flag opens a frame panel. If the page has fewer frames, the app adds frames. `--brush-modes` opens the list of the brush modes, `--worlds-menu` opens the menu of the worlds, `--panels-menu` opens the Panels menu, and `--view-menu` opens the View popover of the readout. `--world-form new` or `--world-form properties` opens the form of the world. `--measure "0,0 40,10 20,40 0,0"` selects the Measure tool and adds a path of longitude and latitude pairs, and a repeated first point closes the path. `--safe-area` gives the bands of the device at the top, the right, the bottom, and the left. For example, `--size 393x852 --safe-area 59,0,34,0` draws an iPhone 16 in portrait. `--text-size` gives the text size setting of the system, from `xs` to `xxxl` and from `ax1` to `ax5`. The default is `l`. `--camera-region` gives the region of a camera at the left, the top, the width, and the height, and the picture shows its outline. For example, `--size 466x678 --safe-area 0,0,34,0 --camera-region 409,9,30,30` draws the outer screen of iPhone Duo in portrait. With `--view flat` it draws the flat view of the world, and `--flat-projection` and `--flat-center` set its projection. With `--workspace atlas` it draws the Atlas workspace. With `--map-only` it draws the map alone. `--export` picks PNG or PDF from the file name. `--export-atlas` writes one PDF with every page. `--export-page` writes one page as PNG or PDF. Text in a PDF stays text. `--probe` prints the color of one map pixel. `--report` prints the layers and the label counts. `--stroke-test` paints the fixed strokes of the debug panel and prints the stroke delay.

| Argument | Meaning |
| --- | --- |
| `--workspace <NAME>` | `globe` or `atlas`. The default is `globe`. |
| `--projection <ID>` | Projection of the first map: `equirectangular`, `equal-earth`, `mercator`, `lambert-azimuthal`, `orthographic`, `stereographic`, `polar-stereographic`, `lambert-conformal`, `albers`, or `transverse-mercator`. The default is `equal-earth`. |
| `--center <LON,LAT>` | Center of the projection |
| `--radius-km <KM>` | Radius of the world. The default is 6371. A project file that exists gives its own radius. |
| `--project <GPKG>` | Project file for the world, the vector layers, and the heightmap |
| `--projects-dir <DIR>` | Folder of the project files of the start screen |
| `--cloud-dir <DIR>` | A second folder of project files, which the app shows as the iCloud Drive folder |
| `--tool <TOOL>` | Choose this tool: `pan`, `brush`, `line`, `polygon`, `point`, `select`, or `measure`. A vector tool selects the first visible layer of its kind, and the brush selects the first raster layer. |
| `--sheet-detent <DETENT>` | With `--layout pad` on a compact screen, the place of the sheet of the open panel: `title`, `half`, or `full` |
| `--start-screen` | Show the start screen. With `--screenshot`, draw it. |
| `--look-at <LON,LAT>` | Put this place at the middle of the view, on the globe and on the map |
| `--zoom <F>` | Zoom factor on the fitted view, on the globe and on the map |
| `--face-size <N>` | Pixels on one edge of a face of a raster layer that the app makes with no choice from you, for example at an import. The form of a new raster layer also offers this size and starts on it. With no flag, the window uses 8192 and a run without a window uses 1024. A raster layer of a project file keeps its own face size. |
| `--settings` | Open the Settings page at the start. With `--platform win`, a screenshot shows the choice of the graphics backend. |
| `--feature <FEATURE>` | Turn on a feature that is not complete, for this run: `rock-layers`. You can give the flag more than once. |
| `--raster-form` | Open the form of a new raster layer at the start |
| `--export-form` | With `--workspace atlas`, open the export form at the start |
| `--export-format <FORMAT>` | With `--export-form`, the format of the form: `pdf` or `png` |
| `--export-range <PAGES>` | With `--export-form`, the pages of the range of the form, for example `1-4,7`. An atlas with fewer pages gets new pages. |
| `--stops-page` | With `--panel layers`, open the page of the color stops of the active raster layer |
| `--range-page` | With `--panel layers`, open the page of the elevation range of the active height layer |
| `--layer-export-form` | Open the export form of the selected raster layer, or of the first height layer |
| `--layer-export-region <REGION>` | With `--layer-export-form`, the region of the form: `world`, `view`, or `custom` |
| `--layer-export-format <FORMAT>` | With `--layer-export-form`, the format of the form: `geotiff16`, `geotiff32`, `png16`, `png8`, or `r16` |
| `--layer-export-values <VALUES>` | With `--layer-export-form`, the values of the form: `layer`, `data`, or `MIN,MAX` |
| `--layer-export-content <CONTENT>` | With `--layer-export-form`, the image of the form: `levels` or `colors` |
| `--layer-export-projection <PROJECTION>` | With `--layer-export-form`, the projection of the form, for example `equal-earth` |
| `--layer-export-bounds <W,E,S,N>` | With `--layer-export-form`, a custom region of the form, in degrees |
| `--about` | Open the About card |
| `--ramp-editor` | Open the editor of a new ramp. With `--layout pad`, it opens on the page of the color ramps of the active raster layer |
| `--import-ramp <FILE>` | Add the blocks of color of this legend image to the color ramps, and give the selected raster layer one band for each block |
| `--import-heightmap <FILE>` | Import this equirectangular PNG or TIFF heightmap into the globe |
| `--fit` | With `--screenshot`, leave the fit of `--import-heightmap` open |
| `--fit-points <BLACK,SEA,WHITE>` | With `--fit`, put the black point, sea level, and the white point at these greys, in percent |
| `--fit-form` | With `--screenshot`, show the form of a new height layer with the image of `--import-heightmap`, before the fit |
| `--export-heightmap <FILE>` | Export the first height layer of the project file of `--project` to this file, and exit. The extension picks the format: `.tif` or `.tiff` for a GeoTIFF, `.png` for a grayscale PNG, and `.r16` or `.raw` for raw 16-bit levels |
| `--export-bits <BITS>` | With `--export-heightmap`, the bits of a sample: `8` for a PNG, `16`, or `32` for a GeoTIFF of values. The default is `16` |
| `--export-size <WxH>` | With `--export-heightmap`, the width and the height of the image, for example `2000x1000` |
| `--export-values <MIN,MAX\|layer\|data>` | With `--export-heightmap`, the values of the lowest and the highest level, for example `-10,8000`, or `layer` for the range of the layer, or `data` for the range of the texels in the bounds |
| `--export-bounds <W,E,S,N>` | With `--export-heightmap`, the region of the image in degrees, for example `-20,40,-10,30`. An east below the west is across longitude 180 |
| `--export-content <CONTENT>` | With `--export-heightmap`, the image: `levels`, which is the default, or `colors`, which needs a GPU |
| `--export-projection <PROJECTION>` | With `--export-heightmap`, the projection of the image, for example `equal-earth`. The default is `equirectangular` |
| `--export-center <LON,LAT>` | With `--export-heightmap`, the center of the projection in degrees |
| `--export-parallels <LAT,LAT>` | With `--export-projection`, the standard parallels of a conic projection |
| `--export-azimuth <DEGREES>` | With `--export-projection`, the azimuth of an oblique projection |
| `--export-resolution <DPI>` | With `--export-content colors`, the dots per inch, which set the width of the lines |
| `--export-atlas <FILE>` | Export all pages of the project file to one PDF file, and exit |
| `--export-page <N> <FILE>` | Export page N of the project file to a PNG or PDF file, and exit |
| `--size <WxH>` | Size in points. The default is 1280x800. |
| `--pixel-ratio <F>` | Pixels per point of the output |
| `--hide <LAYER>` | Hide the layer with this name |
| `--no-labels`, `--no-graticule` | Turn the labels or the graticule off |
| `--smoke-frames <N>` | Open the window, draw N frames, and exit |

## Run on an iPad

You need a Mac with Xcode 27.1 or later.

Do these steps one time, on the Mac:

1. Install the tools:

   ```sh
   brew install xcodegen
   rustup target add aarch64-apple-ios
   xcodebuild -downloadPlatform iOS
   ```

   The last command downloads about 9 GB.

Do these steps one time, on the iPad:

1. Connect the iPad to the Mac with a USB cable, and unlock the iPad.
2. If the iPad asks "Trust This Computer?", tap Trust, and type the passcode of the iPad.
3. Open Settings, then Privacy & Security, then Developer Mode. Turn on Developer Mode.
4. The iPad asks to restart. Tap Restart.
5. After the restart, unlock the iPad, and tap Turn On in the Developer Mode alert.

If Developer Mode is not in the list, run the script below one time. The script fails, and then Developer Mode shows in the list.

Then connect the iPad, unlock it, and run this script:

```sh
scripts/app-ipad.sh
```

The script builds the app, installs it on the iPad, and starts it. It prints four steps and then "Done". The first build takes a few minutes, because it makes PROJ for iOS.

If the script stops, it prints the cause and what to do. These are the usual causes:

| Message | What to do |
| --- | --- |
| No iPad found | Make sure that the cable is connected and that the iPad is unlocked. Tap Trust on the iPad. |
| No Apple developer team found | Open the Xcode app. In the menu bar, select Xcode, then Settings, then Accounts. Press the plus button and sign in with your Apple ID. |
| The build failed | Read the lines above the message. The full log is in `target/ios/vale-app/xcodebuild.log`. |
| The app is installed, but it did not start | On the iPad, open Settings, then General, then VPN & Device Management. Tap your developer name, and tap Trust. Then tap the Vale icon. |

To build for the iOS simulator on a Mac with Apple silicon, run these commands:

```sh
rustup target add aarch64-apple-ios-sim
cd crates/vale-app/ios
xcodegen generate
xcodebuild -project ValeApp.xcodeproj -scheme ValeApp -sdk iphonesimulator -arch arm64 CODE_SIGNING_ALLOWED=NO build
```

The iOS target is in `crates/vale-app/ios`. `project.yml` describes the Xcode project. `build-rust.sh` builds the Rust static library, and `toolchain.cmake` tells the PROJ build which iOS SDK to use. The static PROJ library holds its own database, so the app bundle needs no PROJ data files.

## Get a PR build on an iPad

CI uploads a build to TestFlight for each PR from a branch of this repository, and for each push to `main` that changes the app. The TestFlight app on the iPad or on the iPhone then offers the build. The upload needs a membership in the Apple Developer Program.

Do these steps one time:

1. In the Apple developer account, register the bundle ID `dev.vale.app`. If the ID is not free, change `PRODUCT_BUNDLE_IDENTIFIER` in `crates/vale-app/ios/project.yml`.
2. In App Store Connect, create the app record with that bundle ID.
3. In App Store Connect, under "Users and Access", create an API key with the Admin role. Xcode can sign the build only with an Admin key. Download the `.p8` file.
4. In the GitHub repository, add these Actions secrets:
   - `ASC_KEY_P8`: the full text of the `.p8` file.
   - `ASC_KEY_ID`: the key ID.
   - `ASC_ISSUER_ID`: the issuer ID, from the same page as the key.
   - `APPLE_TEAM_ID`: the team ID, from the membership page of the developer account.
5. In App Store Connect, under "TestFlight", create an internal group, turn on automatic distribution, and add yourself.
6. On the iPad, install the TestFlight app and sign in with the same Apple account.

CI uploads an app to TestFlight only if the PR changes the app. After a push to a PR, a comment on the PR shows the build number and the state of the upload. Apple needs some minutes to process each upload. When the comment says that the build is ready, open TestFlight on the iPad and install it.

The version of a PR build is `0.1.<PR>`. A build of `main` and a release build have the workspace version, for example `0.2.3`. The workspace version is 0.2.0 or higher, so the row of `main` is above the rows of the PRs. The build number is the highest build number in App Store Connect plus one, so it increments with each upload. The "What to Test" text of a PR build holds the PR number, the PR title, and the iPad test section and the iPhone test section of the PR description.

When a PR is merged or closed, the workflow `testflight-expire.yml` expires its TestFlight builds. TestFlight thus shows only `main`, the releases, and the open PRs.

A PR from a fork gets no secrets. CI then makes the archive with no signature and uploads nothing.

All builds have the same bundle ID, so a new build installs over the old one and keeps the app data. A TestFlight build stops after 90 days.

The app writes a log to `vale-log.txt` in its Documents folder. The Files app shows the file under "On My iPad > Vale" or "On My iPhone > Vale". The log holds the warnings and the errors, the panics, the normal exit, the memory use, the changes of the thermal state, the changes between the foreground and the background, and the time of each step of the open of a world. If the app closes with no crash notice, send this file. To send it, tap "About Vale" in the menu of the worlds, and then tap "Share log…". The share sheet holds the log and the newest trace.

On Android, the worlds, `vale-log.txt`, and the traces are in the folder `files/Projects` of the private storage of the app. "Show files" on the About card opens this folder in the file browser of Android, which also has the location "Vale" in its side menu. The file apps of some makers, for example "My Files" of Samsung, do not show the location. "Share log…" on the About card opens the share sheet with the log and the newest trace.

On the desktop, the app window writes `vale-log.txt` in the folder of the projects. A run with no window, for example a screenshot, does not write it. The log holds the warnings and the errors, the panics, the time of each step of the open of a world, and the exit. "Show log" on the About card shows the file in the file manager. These are the folders:

| Platform | Folder |
|---|---|
| macOS | `~/Library/Application Support/Vale` |
| Windows | `%APPDATA%\Vale` |
| Linux | `$XDG_DATA_HOME/vale`, or `~/.local/share/vale` |

On Windows, if the main thread panics, the app shows a dialog with the panic and the path of the log, and then the app stops.

The first line of each run gives the version, the build number, the commit, the platform, and the device, for example `start, Vale 0.1.456, build 2045, commit abc1234, iPadOS 18.2, iPad14,1`. CI sets the build number in `VALE_BUILD` and the commit in `VALE_COMMIT` at build time. The Android build also sets the version in `VALE_VERSION`. A local build has the build number `dev`.

At each start, the log also has the GPU, the driver, and the backend, for example `gpu: NVIDIA GeForce GTX 1080, driver NVIDIA 580.196.07, backend Vulkan`. Each compile of a shader adds a line with its name and its time, for example `compile stamp raise: 24 ms`. The groups `globe shaders`, `flat shaders`, and `line shaders` have a line each too. The log also has each GPU failure.

To time a first start, delete `pipelines.bin` in the folder of `settings.txt`. The driver can have its own cache. With an NVIDIA driver on Linux, `__GL_SHADER_DISK_CACHE=0` turns it off.

The log holds no name of the user. The home folder shows as `~`, and the name of a user in a path shows as `<user>`. When the app opens a log, it also removes the names from the old lines.

On Windows, the window uses DX12, or GL if no DX12 adapter is found. The Windows build links DXC, the shader compiler of DX12, into the exe. To use another backend, change "Graphics backend" on the Settings page, or set `WGPU_BACKEND`, for example to `vulkan`. `WGPU_BACKEND` has priority over the setting.

A feature that is not complete is off until you turn it on. Open the Settings page, and use the switch below "Experiments". On the desktop, you can also use the flag `--feature`. The switch hides and shows only the controls. A project keeps its data while the feature is off.

The settings are in `settings.txt`. On the desktop, the file is in the folder of the log. On the iPad and the iPhone, it is in the Application Support folder, and on Android, it is in the private folder of the app. To go back to the default settings, delete the file. While the app starts with a backend that the user chose, the file `gpu-start.txt` is in the same folder.

To record a performance trace on the iPad, turn on "Debug" at the bottom of the toolbox, and tap "Start trace". Do the slow action, and then tap "Stop trace". The app writes the trace to `vale-trace-<time>.json` in the same folder as the log. The trace holds the time of each frame, of the brush work, of the saves and the undo steps, and of the GPU work. It also holds the thermal state of the device. When the thermal state rises, iOS slows the device. If the GPU has timestamp queries, the trace also holds the GPU time of each render pass. The GPUs of the iPad, the iPhone, and the Macs with Apple silicon have them. The GPU time of a copy is not in the trace. The spans `particles.flood`, `particles.water`, and `particles.cut` give the parts of a step of Erode with Particles. The field `gpu` of `particles.water` tells if the GPU did the work, and `side` is the number of cells along one side. To compare the GPU with the CPU, turn off "Particles on GPU" in the Debug panel. On the desktop, set `VALE_TRACE_DIR` to a folder to record a trace of the whole run. This command prints a summary of a trace:

```sh
scripts/trace-summary.py vale-trace-1764000000.json
```

To find out if the work grows during a long trace, or if the device slows because of heat, compare the parts of the trace. This command prints the frame times and the span times of four equal parts, side by side:

```sh
scripts/trace-summary.py vale-trace-1764000000.json --split 4
```

You can also open the file in Perfetto, at ui.perfetto.dev.

The job `testflight` in `.github/workflows/ios-app.yml` does the work, with `scripts/testflight/testflight.py`.

## Run on Android

You need Linux or a Mac, with JDK 21 or later, the Android SDK, and an Android tablet with Android 10 or later.

Do these steps one time, on the computer:

1. Install the Android SDK, for example with Android Studio. Set `ANDROID_HOME` to its folder.
2. Install the NDK and the Rust tools:

   ```sh
   "$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" "platform-tools" "ndk;30.0.16248370"
   rustup target add aarch64-linux-android
   cargo install cargo-ndk
   ```

   The NDK version is `ndkVersion` in `crates/vale-app/android/app/build.gradle.kts`.

Do these steps one time, on the tablet:

1. Open Settings, then "About tablet". Tap "Build number" seven times.
2. Open Settings, then "System", then "Developer options". Turn on "USB debugging".
3. Connect the tablet to the computer with a USB cable. If the tablet asks "Allow USB debugging?", tap Allow.

Then connect the tablet and run this script:

```sh
scripts/app-android.sh
```

The script builds the app, installs it on the tablet, and starts it. It prints four steps. The first build takes a few minutes, because it makes PROJ for Android.

The debug key of the computer signs the build of the script, and the Vale key signs the builds of CI. Android does not install a build over a build with another signature. If the install fails with `INSTALL_FAILED_UPDATE_INCOMPATIBLE`, remove Vale from the tablet, and run the script again. The removal deletes the projects on the tablet. To sign the build of the script with the Vale key, set the four `VALE_KEY*` variables of the next section.

The Android target is in `crates/vale-app/android`. It is a Gradle project. `build-rust.sh` builds the Rust library `vale-android` with `cargo-ndk`, and Gradle runs it before each build. `toolchain.cmake` tells the PROJ build which NDK to use. The Java class `MainActivity` sends the window insets, the height of the soft keyboard, the back gesture, and the reports of low memory to the library. The library calls it for the document picker, the save dialog, the share sheet, and the clipboard. The Java class `SaveActivity` opens the save dialog and copies an export to the picked place. The Java class `FilesProvider` shows the projects folder in the Files app. The module `documents` of `vale-app` has its rules and its tests.

## Get a PR build on Android

CI builds an APK for each PR that changes the app and for each push to `main`. A comment on the PR links the APK of its newest commit. GitHub keeps the APK for 14 days. To download it, you must be signed in to GitHub.

CI also builds the app for x86_64 and starts it in an Android emulator of a tablet with Android 15. The job waits for the first frame of the app, and then taps "New world…" and "Create world". It fails if the app stops, if the app does not draw a frame, or if the middle of the screen does not show the globe. The job then imports a GeoJSON file with the document picker, copies the version, saves a PDF with the copied text as its name, and opens the share sheet with a second PDF. It then reports low memory. At the end, it reads the new world through the files provider, opens the share sheet of the log and the file browser, and runs the instrumentation tests of `crates/vale-app/android/app/src/androidTest`. The artifact `android-emulator` holds the logcat and a screenshot of each step. The taps are for the Pixel Tablet in landscape. The workflow "Dailies" does not start the emulator, because CI on `main` already tests the same commit. To build for x86_64 on your computer, add `-PvaleAbi=x86_64` to the Gradle command.

The Vale key signs the APKs of CI, so each build installs over the one before it and keeps the projects. Do these steps one time to make the key:

1. Make the key:

   ```sh
   keytool -genkeypair -v -keystore vale.jks -alias vale -keyalg RSA -keysize 4096 -validity 10000
   ```

   Keep `vale.jks` and its passwords in a safe place. A build with another key does not install over the builds of this key.
2. In the GitHub repository, add these Actions secrets:
   - `ANDROID_KEYSTORE`: the file `vale.jks` in base64, from `base64 -w0 vale.jks`.
   - `ANDROID_KEYSTORE_PASSWORD`: the password of the keystore.
   - `ANDROID_KEY_ALIAS`: the alias of the key, for example `vale`.
   - `ANDROID_KEY_PASSWORD`: the password of the key.

Without the key, the debug key of the CI runner signs the APK. That key changes with each run, so remove Vale from the tablet before you install the next build. A PR from a fork gets no secrets, so its APK always has the debug key.

To build an APK with the Vale key on your computer, set `VALE_KEYSTORE` to the path of `vale.jks`, and set `VALE_KEYSTORE_PASSWORD`, `VALE_KEY_ALIAS`, and `VALE_KEY_PASSWORD`.

Do these steps one time, on each tablet:

1. Open the APK on the tablet, for example from the download in the browser.
2. If Android says that the browser cannot install apps, tap Settings, and turn on "Allow from this source". Then go back, and tap Install.

The version of a PR build is `0.1.<PR>`, as on TestFlight. A build of `main` has the workspace version. The version code is the count of minutes from the start of 2026 to the build, so a newer build always has a higher code. Android does not install a build with a lower code over a build with a higher code.

The job `android` in `.github/workflows/android-app.yml` does the work.

## Dailies

Once a day, the workflow "Dailies" (`daily.yml`) gives the newest builds of `main` to the testers. The workflow builds each part that is not at the newest commit of `main`, so a part that failed is built again in the next run. If all parts are at the newest commit, the workflow does nothing. For each part, it does these things:

- It builds the desktop app and puts the files in the pre-release "Dailies", with the tag `dailies`. The links of the files do not change, for example `https://github.com/zachhannum/vale/releases/download/dailies/Vale-macos.dmg`.
- It builds the iOS app from the same commit, uploads it to TestFlight, adds it to the daily TestFlight group, and submits it to Beta App Review. While another build waits for Beta App Review or is in review, the workflow holds the new build: it does not go to the group, and the next run builds and submits again. Each hour, the workflow `testflight-announce.yml` gives the newest daily build to the group and to Beta App Review if the upload job did not. It holds the build in the same way.
- It builds the Android APK from the same commit and puts it in the pre-release "Dailies" as `Vale-android.apk`. Its link does not change.

The desktop files and the APK also go to a dated pre-release of the commit, for example `daily-2026-12-23-ff111cc`. The date is the UTC date of the commit. The notes list the changes since the dated pre-release before it. The posts in `#dailies` link to the dated pre-release, so the links in an old post still give the build of that post. CI does not delete the dated pre-releases. To see them all, open `https://github.com/zachhannum/vale/releases?q=daily`. TestFlight builds expire after 90 days.

Each daily build goes to the Discord channel `#dailies`, with the commits since the last daily build. Apple must approve a TestFlight build before the testers can install it. Each hour, the workflow `testflight-announce.yml` asks App Store Connect for the builds of the daily group. It posts each build that Apple approved and that is not posted, oldest first. This includes a build that you add to the group by hand. GitHub delays scheduled runs by hours and drops some of them, so `daily.yml` starts four times a day. A run when `main` did not change does nothing. To make the dailies at once, start the workflow from the Actions tab.

The channel `#dailies` has one pinned message for each platform: desktop, iPad and iPhone, and Android. After each post of a daily build, CI changes the pinned message of that platform to show the same build. If the change fails, the post still succeeds, and the run shows a warning. Only the webhook of `#dailies` can change the pinned messages, so each pinned message must be a message that this webhook posted. Any daily post works.

If someone deletes or unpins the pinned message of a platform, do these steps:

1. In `#dailies`, find the newest daily post of that platform, and copy its message ID.
2. Pin that post.
3. In the variable `DISCORD_DAILY_PINS`, change the ID of that platform to the copied ID.

If you change the webhook of `#dailies`, the old posts cannot change. Make the pinned messages again:

1. Run `DISCORD_WEBHOOK=<webhook of #dailies> scripts/ci/discord.py make-pins`. It posts three messages and prints their IDs.
2. Pin the three messages in Discord, and unpin the old ones.
3. Set the variable `DISCORD_DAILY_PINS` to the printed text, with `gh variable set DISCORD_DAILY_PINS --body '<text>'`.

A daily build has the newest changes, and it can be unstable. The notes of "Dailies", the "What to Test" text, and each post say so. The disk image is notarized. The Windows build has no signature, so Windows SmartScreen shows a warning when you open it. To open it, click "More info", and then "Run anyway".

The notes of "Dailies" hold the state of the dailies in a hidden marker. Do not remove the marker.

These settings of the repository configure the dailies:

- `TESTFLIGHT_DAILY_GROUP`: the variable with the name of the daily TestFlight group.
- `TESTFLIGHT_DAILY_LINK`: the variable with the public link of that group.
- `DISCORD_DAILIES_WEBHOOK`: the secret with the webhook of `#dailies`.
- `DISCORD_DAILY_PINS`: the variable with the IDs of the pinned messages of `#dailies`.
- The secrets of the Vale key, in "Get a PR build on Android". Without them, each Android daily has another signature, and it does not install over the one before it.

## Make a beta release

1. On the Actions tab, select the workflow "Release", and click "Run workflow" on `main`.
2. Select the part of the version to increment: major, minor, or patch.

If CI did not pass on the latest commit of `main`, the workflow stops with no change. If CI passed, the workflow increments the workspace version in `Cargo.toml` and `Cargo.lock`, commits to `main`, and pushes the tag `vX.Y.Z`. The push of the tag starts the workflow again, and it makes the beta builds:

- A TestFlight build with the release notes as the "What to Test" text. The build goes to the external group, and Apple then does a Beta App Review of it. After Apple approves the build, the public link of the group installs it.
- A GitHub Release with the release notes, `Vale-macos.dmg`, `Vale-windows.exe`, and `Vale-linux.tar.gz`.

The workflow posts the GitHub Release to the channel `#desktop` of the Discord server. Each hour, the workflow `testflight-announce.yml` asks App Store Connect about the TestFlight build of the latest release. When Apple approves the build, the workflow posts it to the channel `#ios`, and it adds the public link of the external group to the GitHub Release. The secrets `DISCORD_DESKTOP_WEBHOOK` and `DISCORD_IOS_WEBHOOK` hold the webhooks of the two channels, and the variable `TESTFLIGHT_PUBLIC_LINK` holds the public link.

The release notes list the subjects of the commits after the last release. This command prints them:

```sh
scripts/testflight/testflight.py release-notes --tag v0.2.1
```

If a build of a release fails, rerun the failed jobs of the run. A second attempt replaces the files of the GitHub Release.

Do these steps one time:

1. Install the release GitHub App on the repository. The app needs write access to the contents.
2. Add the ID of the app as the Actions variable `RELEASE_APP_ID`, and its private key as the Actions secret `RELEASE_APP_PRIVATE_KEY`.
3. In the ruleset of `main`, add the app to the bypass list. The workflow then can push the release commit to `main` with no PR.
4. In App Store Connect, under "TestFlight", create an external group for the releases, and turn on its public link. If the app has more than one external group besides the daily group, set the Actions variable `TESTFLIGHT_EXTERNAL_GROUP` to the name of the group of the releases.
5. Under "Test Information", give the beta app description, the feedback email, and the privacy policy URL. The privacy policy is `docs/PRIVACY.md`.

## The labeler demo

```sh
cargo run --release -p vale-labeler-demo -- --preset world --out target/demo/world.png
```

The preset `conic` shows Europe in a Lambert conformal conic projection. The country names follow the parallels:

```sh
cargo run --release -p vale-labeler-demo -- --preset conic --out target/demo/conic.png
```

The preset `avoid` shows the same map, but the rivers and the borders are forbidden obstacles for the other labels:

```sh
cargo run --release -p vale-labeler-demo -- --preset avoid --out target/demo/avoid.png
```

## Tests

```sh
cargo test --workspace
```

The tests that read pixels from a GPU render have the attribute `#[ignore = "gpu"]`. These commands run them. The first command skips the ignored tests with the prefix `manual_`, which save pictures or give times:

```sh
cargo test -p vale-app -- --ignored --skip manual_
cargo test -p vale-terrain --features gpu --test gpu -- --ignored
```

The brush suite paints with each mode of the brush through the app, and makes sure that the brush works on the GPU. It is the module `brush_suite` of `vale-app`, and its table has one stroke for each mode. This command runs it and prints the report:

```sh
DISPLAY=:99 cargo test -p vale-app --test brush_suite -- --ignored --nocapture
```

This command opens a project with a height layer of 8,192 texels on a face three times, and prints the time of each step of the open. The first run makes the project in `target/tmp/open`. To open another project file, set `VALE_OPEN_PROJECT` to its path.

```sh
DISPLAY=:99 cargo test --release -p vale-app --test open -- --ignored --nocapture manual_open_times
```

On Linux, the GPU tests can use Lavapipe, the software Vulkan driver of Mesa. Set `VALE_SCREENSHOTS=1` to save the pictures of the UI tests in `target/app`.

Update the reference files of the demo with `VALE_UPDATE_REFERENCE=1`.
