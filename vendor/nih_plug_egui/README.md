# nih_plug_egui (vendored)

Copied from [robbert-vdh/nih-plug](https://github.com/robbert-vdh/nih-plug) at `de42101` (ISC, see
`LICENSE`). Wired in with a `[patch]` entry in the top-level `Cargo.toml`. Changes:

- `editor.rs`: resize requests store the new size before asking the host (upstream sent the old size)
  and pass physical pixels to `queue.resize()` (upstream passed logical pixels, which broke the
  viewport at host scales other than 1.0, such as 125% Windows scaling in FL Studio).
- `resizable_window.rs`: `ResizableWindow::keep_aspect()` locks corner-drag resizing to a fixed
  aspect ratio (dragging follows the diagonal) and corrects a restored size that is off it.
- `lib.rs`: `EguiState::set_requested_size()` is public, so the plugin can offer size buttons.
- `Cargo.toml`: enables egui-baseview's `windows_keyboard_workaround` (BillyDM/egui-baseview#20), so
  text fields receive keystrokes in hosts that don't hand keyboard focus to the plugin window.
