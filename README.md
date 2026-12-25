# Moonshine

Play your own copy of the Xbox Series game on a Windows PC. Pick a console or a PC preset and press Play.

## Download

Get MoonshineSetup from the [latest release](https://github.com/getmoonshine/moonshine/releases/latest).

It is the only file you need besides the game. This page is the only official download.

## What you need

- **Your own copy of the game.** No game files are included, and we can't help you find any.
- **Windows 10 or 11, 64-bit,** and a processor with AVX2.
- **An NVIDIA RTX card, or a Radeon RX 6000 or newer.** 8 GB of video memory is best. The PC Low preset is made for 6 GB. Radeon support is experimental.

## First start

The first start takes 30 minutes or more while Moonshine builds shaders for your graphics card, and longer on an older processor. It is not stuck, so leave it running. This happens once, and again after you update your graphics driver.

Windows may warn you that the installer is from an unknown publisher. That is because it isn't signed.

## Updates

In Moonshine, open System and press Update Moonshine.

## What's in this repository

| Folder | What it is |
| --- | --- |
| `apps/larp`, `crates` | The core that runs the game (Rust) |
| `launcher` | The Moonshine launcher (Tauri and TypeScript) |
| `shaders` | Replacement shaders |
| `scripts` | Build scripts, and the installer in `make-installer.ps1` and `moonshine-setup.nsi` |
| `docs` | Notes. VODKA's own README and changelog are in `docs/upstream` |

`MOONSHINE.md` lists what Moonshine changes.

## Building it

You need Rust, Node.js, Visual Studio Build Tools with the C++ x64 tools, and the Windows SDK. Set `DXC` to the full path of the SDK's x64 `dxc.exe`, then:

```
cargo build --locked --release -p larp

cd launcher
npm install
npm run build
cd src-tauri
cargo build --locked --release
```

Set `MOONSHINE_PUBLIC=1` first to build the same edition as the release.

## License and credits

Moonshine is free software under the GPL-3.0-or-later. It is a fork of VODKA 0.9.0 by skuza, which grew out of larp / LarpCity. Their notices are kept, and third-party licenses are beside the code they cover.

Moonshine is not connected to or approved by the game's developer or publisher, or by any console maker.
