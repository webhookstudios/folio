# Folio app icon

<img src="folio.svg" alt="Folio app icon: a Sedge teal rounded square with cream stacked sheets and ribbon" width="128">

Licence: [LICENSE.txt](LICENSE.txt) (`MIT OR Apache-2.0`, like the repo).

## Files

| File | What it is |
|---|---|
| `folio.svg` | master vector |
| `folio-1024.png` | 1024 px runtime Dock icon on macOS (`apps/folio/src/main.rs`) |
| `folio.icns` | macOS icon (16–1024 px) |
| `folio.ico` | Windows icon (16–256 px), embedded in `folio.exe` by `apps/folio/build.rs` |
| `folio-document.svg` | Windows PDF file icon master (Lucide document outline + PDF badge; no font dependency) |
| `folio-document.ico` | Windows PDF file icon (16–256 px), embedded as resource 2 in `folio.exe` |
| `hicolor/<n>x<n>/apps/io.github.webhookstudios.Folio.png` | Linux hicolor theme, 16–512 px; the 256 px one is the runtime icon on Windows and Linux |
| `hicolor/scalable/apps/io.github.webhookstudios.Folio.svg` | Linux scalable icon (copy of the master) |

Where it shows: `apps/folio/src/main.rs` sets the window icon (Dock, taskbar, Alt-Tab, launcher) and the
Wayland app id `io.github.webhookstudios.Folio`; `packaging/linux/io.github.webhookstudios.Folio.desktop` names the
hicolor icon.

Windows PDF files use resource 2 (`"folio.exe",-2`) when Folio is chosen as the default
reader; the app keeps resource 1. The document outline is adapted from Lucide `file-text`
1.49.0 (ISC); its badge and outlined lettering are original (`MIT OR Apache-2.0`), covered by
[LICENSE-document.txt](LICENSE-document.txt). Both icons are embedded, requiring no runtime
sidecar.

## Regenerate

```sh
packaging/icons.sh        # needs resvg and python3; iconutil (macOS) for the .icns
cargo xtask assets        # then update the sha256 values in ATTRIBUTION.toml and run with --write
```
