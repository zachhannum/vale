# wgpu-hal, patched for Vale

This is a copy of `wgpu-hal` 30.0.1 from crates.io, with a small change. The root `Cargo.toml` uses it through `[patch.crates-io]`. The license is the license of wgpu: `MIT OR Apache-2.0`.

The change writes the error of each Metal command buffer that fails to the `log` crate, and it tells the app that a command buffer failed. The app writes these errors to its log file. wgpu does not report a Metal command buffer that fails, and iOS then ignores the later command buffers of the app.

## The change

To upgrade wgpu, apply these changes to the new version of `wgpu-hal`:

1. In `src/metal/command.rs`, `begin_encoding` makes the command buffer from an `MTLCommandBufferDescriptor` with the error option `EncoderExecutionStatus`, and it keeps the setting of retained references.
2. `begin_encoding` calls the new function `log_failure` on the command buffer. `log_failure` adds a completed handler. If the status of the command buffer is `Error`, the handler writes one line at the level `error`: the label of the command buffer, the description, the domain, and the code of the error, the time that the GPU ran the command buffer, and the label and the error state of each encoder. The handler reads the label of an encoder as a string or NULL. After an error, iOS ignores each later command buffer of the app with the error `AccessRevoked`. The handler logs only the first of these.
3. `src/lib.rs` has a flag that is set when a command buffer fails, and the public function `command_buffer_failed` that reads it. `log_failure` sets the flag. In `src/metal/mod.rs`, the completed handler of the fence signal and `Fence::get_latest` set it before they publish the fence value of a command buffer with the status `Error`. So a `map_async` callback that follows the failure sees the flag. Metal reports a failed command buffer to wgpu as a complete one, and the readback then gives bytes that the GPU did not write.
4. In `Cargo.toml`, `objc2-foundation` also has the features `NSArray`, `NSDictionary`, and `NSEnumerator`.
