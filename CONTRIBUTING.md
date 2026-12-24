# Contributing

Bug reports, ideas and pull requests are welcome. For anything bigger than a small fix, please open an issue first. OtakuBox is for Linux only.

**Please don't post real DLsite material** in issues or pull requests: no covers, no files from works, no cookies. A product code is enough.

## Setup (Fedora)

```sh
sudo dnf install rust cargo nodejs npm webkit2gtk4.1-devel librsvg2-devel dbus-devel \
  gstreamer1-devel gstreamer1-plugins-good gstreamer1-plugins-bad-free gstreamer1-plugins-ugly-free \
  gstreamer1-plugin-libav pulseaudio-utils
sudo dnf group install c-development

npm ci
npm run tauri dev
```

The development version keeps its data in `./dev-data/` and its login in a keyring entry of its own, so it never touches an installed OtakuBox. `OTAKUBOX_DATA_DIR` picks another folder.

### In a browser

`npm run dev`, then `http://localhost:1420/?mock`: the page with an invented library and no backend. Some of the parameters:

- `&open=<id>` opens a work; with `&listen` its tracks, with `&read` the reader (try 1, 13 and 17)
- `&stats`, `&settings`, `&add` open those pages
- `&purchases` pretends a synced purchase list, `&account=<out|in|expired|nokeyring|login>` a login state
- `&fail`, `&badfile` make launches, or exporting and importing, fail
- `&allages` shows only works for all ages (for the screenshots)

## Checks

```sh
npm run check
npm run test:ui
cd src-tauri && cargo clippy --all-targets && cargo test
```

No test contacts DLsite.

## Ground rules

Changes that break these won't be merged.

- **Library folders are read-only.** The one exception is "Make executable", which asks first (`src-tauri/src/launch/perms.rs`).
- **Be gentle with DLsite.** Every request goes through the one gate in `dlsite/client.rs`: one at a time, two seconds apart, never repeated without being asked. No imitating a browser, and no way around regional restrictions.
- **No downloading of works.**
- **The login stays in the keyring.** Cookies never go into the database, files, logs or error messages, and the password is never handled.
- **Test and demo data is invented.** Product codes have 8 digits and start with 99, such as `RJ99000001`.
- **Database changes** are a new file in `src-tauri/src/db/sql/`. Existing ones never change.
- **Programs, files and links are opened through `src-tauri/src/outside.rs`**, so they don't inherit the AppImage's own settings.

## Release builds

```sh
npm run release          # the RPM and the AppImage; add "-- --bundles rpm" or "appimage" for one
npm run test:rpm         # both in clean containers
npm run test:appimage
npm run release:files    # everything to upload, in .release/
```

These need `podman`, `rpm`, `cpio`, `binutils` and `ffmpeg-free`. The AppImage is built in an Ubuntu 22.04 container (`container/appimage.Containerfile`), which takes about 2 GB.

`npm run release` stops if a package has details of the build machine in it, needs a newer glibc than 2.35, or contains something whose licence hasn't been looked at (`scripts/notices.mjs`).

`npm run release:files` also collects the source code of everything third-party in the packages (`scripts/sources.mjs`). The GPL and LGPL ask for that: if you publish packages of your own, publish that archive with them.

`npm run screenshots` makes the README's pictures from the invented library. It needs `chromium`.

## License

By contributing, you agree that your contributions are under the [GPL-3.0-or-later](LICENSE), like the rest of OtakuBox.
