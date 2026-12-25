<div align="center">

<img src="docs/logo-256.png" alt="WacOS logo" width="128" height="128">

# WacOS (fork)

**macOS on top of Windows 11 in native Rust, with more Mac apps and fixes on top of the original project.**

</div>

This is a fork of [renzyxreal/WacOS](https://github.com/renzyxreal/WacOS). WacOS was created by
[renzyxreal](https://github.com/renzyxreal), who wrote the menu bar, Dock, Finder, Spotlight, Control Center, Liquid
Glass, themes and most of the apps. This fork is where changes are worked on to offer back to that project. It is not
an official WacOS release, and it publishes no downloads.

![WacOS in its five themes](docs/screenshots/themes.png)

<p align="center"><sub>Screenshot from the original project: its System 1, Leopard, Sequoia, Tahoe and Golden Gate themes.</sub></p>

## What this fork adds

**New apps**

- Passwords, sharing the vault that Safari saves to.
- Stickies, Voice Memos, Dictionary, Font Book, Chess and Stocks.
- Podcasts, Books and Freeform.
- Mail, Pages, Numbers, Keynote, TV and Find My, as Apple's websites in Mac windows.

**New features**

- Full-screen Spaces and Split View.
- Screen recording, with options for microphone and computer sound.
- Music playlists, Photos albums, Memories and Map.
- Finder: Connect to Server, network computers, Smart Folders and suggested file names.
- Safari: vertical tabs and dark mode for websites.
- Terminal tabs, split pane and profiles.
- Find, replace and print in TextEdit.
- Preview: text search, page editing, forms, passwords, markup and redaction, background removal, color and size
  adjustments, undo and earlier versions, bookmarks, slideshow and PSD files.
- QuickTime trimming and recording, Photo Booth effects and locked notes.

**Fixes**

- Security and performance fixes, including stricter password autofill, confirmation before AI agent mode runs
  commands, and less CPU use by the menu bar clock and Weather widget.
- Dynamic wallpaper and lock screen fixes.
- The installer copes with open Finder windows and files that other programs are using.

The [merged pull requests](https://github.com/oifrenchfry/WacOS/pulls?q=is%3Apr+is%3Amerged) describe each change and
how it was checked.

## How far it has been tested

The changes were built and checked mostly on automated Windows runners, and much of it has not been tried on a real PC.
These in particular are not confirmed to work: signing in to iCloud (Mail, Pages, Numbers, Keynote), TV playback, Find My
after signing in, microphone recording, recording real computer sound, and Windows Hello in Passwords.

Some new features go online: Dictionary (Wiktionary and Wikipedia), Stocks (Yahoo Finance's unofficial service),
Podcasts (Apple's directory and each show's feed), the Photos map (OpenStreetMap) and the apps that open Apple's websites.

## Installing

The [original project's releases](https://github.com/renzyxreal/WacOS/releases/latest) are the official way to install
WacOS. They do not include this fork's changes. To build this code for your own PC, see
[CONTRIBUTING.md](CONTRIBUTING.md). Quit anytime with `Ctrl+Alt+Shift+F12`; `Ctrl+Alt+Shift+F11` is the emergency exit
that brings Explorer back.

## Contributing

WacOS is developed at [renzyxreal/WacOS](https://github.com/renzyxreal/WacOS): see [CONTRIBUTING.md](CONTRIBUTING.md) and
the [WacOS Discord](https://discord.gg/bDVydgSKPv). If you like WacOS, you can
[support its author](https://buymeacoffee.com/renzyx).

## License

**WacOS is source-available, not open source.** Copyright (c) 2026 renzyxx, all rights reserved.
See [LICENSE](LICENSE) for the full terms.

- ✅ You can read the code, build it and run WacOS on your own PCs for personal use, and send pull requests.
- ❌ You can't copy the code (or parts of it) into another project, redistribute WacOS (re-uploads, mirrors,
  repacks, modded builds) or use it commercially without written permission.

Want to use something from WacOS in your own project, or port it? Open an issue and ask first.

Apple's icons, fonts, sounds and wallpapers, and the third-party icon and cursor packs bundled in the release package,
are not covered by the license: they belong to their owners and are included for personal use only.

**Mac lock screen (experimental, `tools\authux`):** built on [AuthUX](https://github.com/world-windows-federation/AuthUX)
by the World Windows Federation and its contributors (wiktorwiktor12, Amrsatrio, rounk-ctrl, AM_Erizur, aubymori,
CatmanFan, LuisYeah1234-hub, Isabella Lulamoon, __haeppy), itself based on the
[ConsoleLogon](https://github.com/world-windows-federation/ConsoleLogon) decompilation. It is a separate program under
**GPL-3.0**, not covered by the WacOS license; its source code (with the Mac-style changes) is attached to each release
that includes it. Thank you to everyone who made it possible.

## Note

Apple, macOS, Finder and related names and icons belong to Apple Inc. This is a personal, non-commercial project
and is not affiliated with Apple. The bundled icons, fonts and sounds are for personal use only.
