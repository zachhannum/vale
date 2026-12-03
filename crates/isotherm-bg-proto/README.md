# isotherm-bg-proto

This prototype runs model steps of Isotherm in the background tasks of iOS and iPadOS. It answers the questions of the spike about background runs. Each step is a step of the real model at rest on a flat world, on the GPU or on the CPU, at the grid 32, 64, or 128.

The app logs each step and each event to `bg-proto.csv` in its Documents folder. A row has the time of the step, the state of the app, the battery, and the thermal state. The Files app shows the file under On My iPhone (or On My iPad), then Isotherm BG.

## Run it

This command builds the app and starts it on a connected iPhone or iPad. It needs Xcode 26 and a paid developer team, because the team must sign the GPU entitlement of the continued processing task.

```sh
scripts/isotherm-bg-proto-ipad.sh
```

This command runs 360 steps on the desktop GPU with no window, and prints the mean time of a step. With no options, it opens the window.

```sh
cargo run --release -p isotherm-bg-proto -- --engine gpu --grid 64 --steps 360
```

This command prints one line for each run of a log:

```sh
python3 crates/isotherm-bg-proto/summarize.py bg-proto.csv
```

## Tests on a device

Do these tests on a recent iPhone and on an M-series iPad, each on the current iOS or iPadOS. Write down the model and the OS version of each device. Before the first test, tap "Allow notifications".

1. The top line of the screen tells whether the system offers the GPU to a continued processing task.

2. For the speed in the foreground, run 1 year at 64 and at 128, on the GPU and on the CPU. Keep the app open.

3. For the speed in the background, do the same runs with "Run in background task with GPU" and with "Run in background task, CPU only". After each tap, go to the home screen at once.

4. For the time limit, start a run of 100 years in a background task, go to the home screen, and lock the device. Do this on the GPU and on the CPU only, on battery and on power. The log has the time from "task started" to "expired".

5. For a run in the foreground that goes to the background, run 10 years at 128 on the GPU in the foreground. Go to the home screen during the run, wait 1 minute, and open the app again. Do it with "Stop foreground run on leaving" off, and again with it on. If the app ends, the log stops. Also do this test in Isotherm itself, with a run at 128 on the GPU, and look in the Console app for errors of Metal.

6. For the processing task, select 100 years and tap "Schedule run on power". Then connect the device to power, lock it, and leave it overnight. To start the task at once, pause the app in the Xcode debugger and type this command:

   ```
   e -l objc -- (void)[[BGTaskScheduler sharedScheduler] _simulateLaunchForTaskWithIdentifier:@"dev.vale.isotherm-bg-proto.overnight"]
   ```

7. On a Mac, open the window with `cargo run --release -p isotherm-bg-proto`. Run 10 years at 128 on the GPU, and hide the window under another window. Do it with "Hold activity (no App Nap)" off and on. Activity Monitor shows App Nap in a column.

After the tests, copy `bg-proto.csv` from each device.
