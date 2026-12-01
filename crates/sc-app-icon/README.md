# sc-app-icon

The app icon choice for every platform. One of 21 preset icons, or on desktop a picture from a file. Platforms only apply the choice through the `AppIconDriver` port.

```rust
let icon = sc_app_icon::register(&mut builder, sc_app_icon::Deps {
    settings,
    driver: Arc::new(MyDriver),
});
```

Register `sc-settings` first. The choice lives in the `appIcon` setting (`ember` by default, a preset id, or `custom`), so the old `appIcon` value is carried over by the settings legacy import. Unknown ids fall back to `ember` and the setting is corrected. Presets are `ember mono glass dusk wave porcelain sakura vinyl aurora neon moon holo paper pixel jelly gold phones cat synthwave cassette classic`, the artwork (512 px webp) is embedded in the crate: `preset_art(id)` gives the bytes for build scripts and drivers.

## Port

`AppIconDriver::allows_custom()` says whether a picture from a file may be used (desktop yes, mobile no: systems only take icons bundled in the app). `apply(&Icon)` gets `Icon::Preset { id, image }` or `Icon::Custom { image }` with the RGBA image. Desktop drivers draw the image, mobile drivers map the preset id to a bundled alternate icon. `NoopDriver` is for tests and headless runs. The driver is called on start (restore) and on every change, never when nothing changed.

## Custom picture

Picked through the `FilePicker` port, decoded with size limits (16 MB, 4096 px; png, jpeg, webp), cropped to a square from the center, capped at 512 px and kept as `app-icon.png` in the data dir, written atomically. Choosing a preset or `app_icon.reset` removes the file. An old `app-icon.png` with the default `ember` setting is taken as the custom picture at start, a stale one next to another preset is removed.

## Slice

`app_icon.state`: `choice` (preset id or `custom`), `version` (grows when the shown picture changes, use it as `?v=` on the current route), `customAllowed`, `presets` (`id`, localized `name`, in catalog order) and `texts` (card title, description, Dock note, button names). Written only when a visible field changes, a language change updates the names.

## Methods

- `app_icon.set {id}` -> state, error `unknown_preset` for ids outside the catalog
- `app_icon.pick` -> state, or `null` when the dialog is cancelled; error `custom_unavailable` when the driver says no, `empty`, `too_large`, `unsupported_format`, `invalid_image`, `io`; messages are in the app language
- `app_icon.reset` -> state, back to `ember`

## Route

Prefix `app_icon`: `current` (also empty path and `current.png`) is the PNG of the shown icon, `no-store`; `<id>.webp` is the artwork of a preset, immutable.

## Handle

`AppIcon::icon_rgba(size)` gives the shown icon as RGBA for the tray and window icons, `current_png()` the PNG bytes, `set_custom_from_path(path)` takes a dropped file.
