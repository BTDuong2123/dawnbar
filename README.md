# Dawnbar

A floating glass bar for Windows 10 (2004 or later) and Windows 11, with one pill in the middle that turns into whatever you need: music, search, notes, a timer. Written in Rust, drawn by the compositor of Windows. No browser engine, no account, no tracking.

Nothing of Windows is replaced until you switch it on: the first start asks for each part.

## Where it comes from

Dawnbar is a changed version of [Smooth](https://github.com/fursonek/smooth) 0.6.1 by fursonek and contributors, changed from 29 December 2026 on. They have no part in this version and do not endorse it. Please do not send them reports about it.

What is different:

- another name and logo, a data folder and registry keys of its own;
- one file as installer, also silent; the first start asks before anything is replaced;
- no use of functions that Windows does not document (`DOCUMENTED_ONLY` in `crates/shapes/src/lib.rs`), and no updating of itself (`SELF_UPDATE` in `crates/core/src/release.rs`);
- a light mode, a page to lighten the computer, a tall Start, less processor time and memory.

`CHANGELOG.md` and `docs/DESIGN.md` are those of Smooth. The names of the crates (`smooth-*`) are kept, so that changes can be compared.

## Build

`build-setup.ps1` writes `dist\Dawnbar-Setup.exe`. It expects Rust (`x86_64-pc-windows-gnullvm`) and llvm-mingw in the folder given with `-Tools`. `store\logo.ps1` draws the icon and the pictures.

    dawnbar.exe --try         beside the Windows taskbar: nothing is hidden, no keys are taken
    dawnbar.exe --restore     bring the Windows taskbar back
    dawnbar.exe --help        everything else

## Licence

GPL-3.0-only, see `LICENSE`. The crates `motion`, `shapes` and `compose` are under MIT or Apache-2.0. Components that are built in: `crates/shell/res/THIRD-PARTY.txt`. Privacy: `store/PRIVACY.md`, and the same text as a web page in `docs/privacy.html`.
