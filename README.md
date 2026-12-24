# OtakuBox

A Linux library app for your DLsite works: games, voice/ASMR, manga, CG and video in one cover grid. It plays, reads and launches them, and keeps track of your time.

> **OtakuBox is unofficial.** It is not affiliated with, endorsed by or connected to DLsite.
>
> **DLsite sells adult works.** Your library shows the titles, covers and descriptions of whatever you add to it. Covers of R-18 works can be blurred in Settings (off by default).

![The OtakuBox library: a grid of covers with filters, sorting and search](docs/screenshots/library.png)

OtakuBox never downloads works. You buy and download them on DLsite yourself, and point OtakuBox at the folder. It only reads that folder: it never renames, moves or deletes anything in it.

## Features

**Library**
- Finds your works by the product codes (RJ, VJ, BJ, RE) in folder and file names, or add them by pasting codes. Nothing is added until you confirm.
- Titles, covers, circles, voice actors and tags come from DLsite and are kept on your computer, so the library works offline.
- Filter by type, rating, circle, voice actor and tag, in any combination. Search works in Japanese and English.
- Your own collections, and your own title, cover or tags for any work, including ones DLsite no longer offers.

**Games**
- Starts Linux games directly, and Windows games through Proton ([umu-launcher](https://github.com/Open-Wine-Components/umu-launcher)) or Wine. Each game gets its own Wine prefix.
- Runs installers, points out missing RPG Maker runtime packages, and counts your playtime.

**Voice works and videos**
- A player with versions (with or without sound effects, by language), resume, speed, loop, a sleep timer and media keys.
- Pauses when your headphones are disconnected, so nothing suddenly plays on the speakers.
- Plays MP3, WAV, FLAC, Ogg, Opus, AAC, M4A, AIFF and WMA, and the sound of videos. Videos themselves open in your video player.

**Manga and CG**
- A reader for folders and ZIP/CBZ archives: single pages, double pages or scrolling, right to left or left to right. It remembers your page. PDFs open in your PDF viewer.

**Stats, export and import**
- Playtime, listening time, and your top works, circles and voice actors.
- Export your library to one readable file and import it on another computer. Folder links, covers and purchases are left out, so it isn't a full backup.

### Screenshots

Everything in these pictures is invented, titles and covers included.

<table>
  <tr>
    <td width="50%"><a href="docs/screenshots/work.png"><img src="docs/screenshots/work.png" alt="A game's details, with its launch panel and playtime"></a></td>
    <td width="50%"><a href="docs/screenshots/listening.png"><img src="docs/screenshots/listening.png" alt="A voice work's track list, with the player playing"></a></td>
  </tr>
  <tr>
    <td align="center">A game</td>
    <td align="center">A voice work</td>
  </tr>
  <tr>
    <td width="50%"><a href="docs/screenshots/reader.png"><img src="docs/screenshots/reader.png" alt="The reader, showing a drawn landscape"></a></td>
    <td width="50%"><a href="docs/screenshots/stats.png"><img src="docs/screenshots/stats.png" alt="Stats: types, playtime and listening time"></a></td>
  </tr>
  <tr>
    <td align="center">The reader</td>
    <td align="center">Stats</td>
  </tr>
</table>

## Install

Download OtakuBox from the [Releases](https://github.com/Glynyc/OtakuBox/releases) page. It's for 64-bit PCs (x86_64) with Linux.

**Fedora (RPM):**

```sh
sudo dnf install ./otakubox-0.1.0-1.x86_64.rpm
```

If the icon is blank after installing, log out of the desktop and back in.

**Other distributions (AppImage):**

```sh
chmod +x otakubox_0.1.0_amd64.AppImage
./otakubox_0.1.0_amd64.AppImage
```

It needs glibc 2.35 or newer: Ubuntu 22.04, Debian 12, and most distributions since 2022.

To check your download, put `SHA256SUMS` from the same page beside it and run `sha256sum -c --ignore-missing SHA256SUMS`.

### For Windows games

Settings shows what's missing on your computer and the command for it. On Fedora:

```sh
sudo dnf install wine glibc-langpack-ja google-noto-sans-cjk-fonts
```

For Proton, install [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher/releases). It downloads Proton the first time you start a game with it.

## Known issues

- Covers may stutter on some systems when you scroll or move the mouse over them.

## DLsite login (optional)

Everything works without an account. If you log in, OtakuBox can list the works you own, so you can add them to your library.

- **It may stop working.** Product details, the login and the purchase list all use DLsite addresses that aren't a public API. DLsite can change them at any time. What's already in your library stays.
- You log in on DLsite's own page. OtakuBox never sees or stores your password.
- The login is kept only in your system's keyring (KWallet or GNOME Keyring). Without a keyring, it lasts until you close OtakuBox.
- Nothing is added without your confirmation, and nothing in your DLsite account is changed.

## Privacy

- OtakuBox contacts DLsite only: for the details and covers of the works you add, and for your purchases if you log in and sync. It sends one request at a time, two seconds apart, and says that it's OtakuBox. It doesn't fetch a work again unless you ask it to.
- There is no tracking and no other server. (umu-launcher downloads Proton by itself.)
- Your library is in `~/.local/share/io.github.glynyc.otakubox/`. It includes the Wine prefixes, where Windows games may keep their saves. Uninstalling OtakuBox leaves that folder alone.

## Build from source

```sh
npm ci
npm run tauri dev
```

[CONTRIBUTING.md](CONTRIBUTING.md) has the packages you need, the checks, and how to build the RPM and the AppImage.

## Credits

**Built with AI assistance:** most of the code was written with Anthropic's Claude (Claude Code), with the design, testing on real hardware and review done by the author.

## License

OtakuBox is free software under the [GNU General Public License, version 3 or later](LICENSE).

The packages contain other free software. Its licences are in `/usr/share/licenses/otakubox/` (RPM) and `usr/share/doc/` (inside the AppImage). Its source code is in `otakubox-<version>-sources.tar`, beside the packages on the Releases page.
