# egui-wgpu, patched for Vale

This is a copy of `egui-wgpu` 0.36.2 from crates.io, with a small change. The root `Cargo.toml` uses it through `[patch.crates-io]`. The license is the license of egui: `MIT OR Apache-2.0`.

The change splits the render pass of a frame at markers. At each marker, a hook can read the image that the frame drew up to that point. Vale uses this to blur the canvas behind a card.

## The change

To upgrade egui, apply these changes to the new version of `egui-wgpu`:

1. Add the file `src/backdrop.rs`, and export its items from `src/lib.rs`. These are the items:
   - `BackdropLevel(pub u32)` is a marker. It is the callback of an `epaint::PaintCallback`. Its methods `paint_callback` and `shape` make the callback and the shape for a rect.
   - `BackdropLayer { tag, end }` is a marker that starts or ends a layer. Its functions `start` and `end` make the two markers of a tag, and its method `shape` makes the shape for a rect.
   - `BackdropHook` is a trait with the method `capture`. The method gets the device, the queue, the encoder, a view of the frame with the usage `TEXTURE_BINDING`, and the size of the frame. The trait has two more methods. `layer_target` gets the size of the frame and the tag of a layer, and returns the texture that the layer draws into, or none. `layer_done` gets the encoder, the tag, and the rect of the end marker in pixels. By default, the first returns none and the second does nothing.
   - `BackdropHooks(pub Box<dyn BackdropHook>)` holds the hook in `Renderer::callback_resources`.
   - `BackdropTarget` holds the color view, the resolve view, the load operation of the first pass, and the depth view.
   - `Renderer::render_with_backdrops` draws the paint jobs in one or more render passes. At a marker with a level above the level of the last capture, it ends the pass, calls the hook, and starts a new pass that loads the color and the depth. It ignores a marker at or below that level. The jobs between a start marker and the next end marker of the same tag draw into the texture of `layer_target`, in passes that clear it first and have no depth. Then it calls `layer_done`, and the frame continues in a new pass that loads the color. It ignores level markers inside a layer, and a start marker with no end marker after it. In a frame with MSAA or a depth buffer, and when `layer_target` returns none, the jobs of a layer draw into the frame. If no hook is registered, it draws one pass.
2. In `src/renderer.rs`, move the loop of `Renderer::render` into `render_jobs`, with a `BufferCursor` that keeps the position in the index and vertex slices. `render` and `render_with_backdrops` both use `render_jobs`.
3. In `Renderer::update_buffers`, do not warn about an unknown paint callback if the callback is a `BackdropLevel` or a `BackdropLayer`.
4. In `src/capture.rs`, split `CaptureState::copy_textures` into `copy_to_buffer` and `blit_to_surface`. `copy_textures` calls both.
5. In `Painter::paint_and_update_textures` in `src/winit.rs`, draw with `render_with_backdrops`. If a hook is registered and the frame has a marker, or if a screenshot is requested, the frame is drawn into the texture of `CaptureState`. That texture has the size and the format of the surface, and the usage `RENDER_ATTACHMENT | TEXTURE_BINDING | COPY_SRC`. Then `blit_to_surface` draws it onto the surface. With MSAA, each pass resolves into that texture.
6. Add the file `src/pass_timer.rs`, and export `PassTimer` and `PassTimers` from `src/lib.rs`. `PassTimer` is a trait with two methods. `pass` gets the device and the name of a pass, and returns a query set and the index of the begin timestamp, or `None`. The end timestamp has the next index. `end_frame` gets the encoder. `PassTimers(pub Box<dyn PassTimer>)` holds the timer in `Renderer::callback_resources`.
   - `render_with_backdrops` asks the timer for each pass with the name "egui", and sets the `timestamp_writes` of the pass.
   - `blit_to_surface` gets a `timestamp_writes` argument. `Painter::paint_and_update_textures` asks the timer for it with the name "egui blit".
   - `Painter::paint_and_update_textures` calls `end_frame` after the last pass of each frame, before it finishes the encoder. That encoder is submitted after the command buffers of the paint callbacks.
   - `PassTimer` has a third method, `split_frame`, which is false by default. When it is true, `render_with_backdrops` splits the main pass at each paint callback. Each callback is a pass of its own, with the name that `CallbackTrait::timing_name` gives. Each run of other jobs between the callbacks is a pass named "egui ui". `CallbackTrait::timing_name` is a new method, and its default is "callback".
