# Zenium

A small Windows tray app for the [Helium](https://github.com/imputnet/helium) browser.
Zenium runs **next to your normal Helium installation**. It is not a fork or a patched build of Helium,
and it does not change any Helium files.
It adds two features in one lightweight process (about 0.8 MB, Rust, no runtime needed):

- **Glass tab bar:** makes Helium's tab bar see-through with an acrylic (frosted) or clear glass effect.
- **Page glass only on the start page (optional):** on normal websites the page area stays opaque while the
  tab bar and the frame around the page keep the glass (see *Start page only* below).
- **Media player:** a compact player with cover art, play/pause, previous/next, ±10 seconds and volume.
  It expands when you hover over it. The tab layout is detected automatically: with vertical tabs it sits
  at the bottom of the tab bar (left or right), with Classic, Dynamic or Compact tabs it is pinned to
  the top right corner and scales with the free space next to your tabs. When there is no room, it moves to
  the bottom left of the window (or hides, if you turn that off).

The interface is available in **English and German** (automatic by Windows language, or set it under
*General › Language*). Colors follow the Windows light/dark mode and accent color.

> Zenium is an independent hobby project. It is not affiliated with Helium, imput or Zen Browser.

## AI Notice

To be upfront: Zenium was built with the help of an AI coding assistant. The ideas, the design decisions and
the testing are mine, most of the code was written by the AI based on that. I wanted the glass look from Zen
Browser in Helium, and this was the way I could make it happen.

I know some people have mixed feelings about AI-written code, and I understand that. That's why the full
source is here: you can read exactly what Zenium does before you run it. It has no network access and only
touches the files listed under [Privacy](#privacy). If you find a bug or something that looks wrong, please
open an issue. I'm happy about every hint.

## Requirements

- Windows 10 or 11 (64-bit)
- Helium browser
- For the glass effect, Helium must run with the start parameter `--disable-direct-composition`.
  Zenium can start Helium with it for you, or add it to your Helium shortcuts (both optional, under *General*).
  In Windhawk mode (see below) the mod adds the parameter itself.
- Optional: [Windhawk](https://windhawk.net) for the Windhawk glass mode.

## Install

1. Download `Zenium.exe` from the [Releases](../../releases) page and put it in a folder where it can stay (for example `%LOCALAPPDATA%\Programs\Zenium`).
2. Start it. The settings window opens, and Zenium lives in the notification area (tray) from then on.
3. Optional: turn on *Start with Windows* under *General*.

Left-click the tray icon to open the settings, right-click it for a quick menu.

### Keyboard shortcuts

| Shortcut | Action |
|---|---|
| Ctrl+Alt+T | Glass effect on/off |
| Ctrl+Alt+K | Use the color under the mouse as tab bar color |

## Glass modes: Classic and Windhawk

Under *Glass › Mode* you can choose how the glass effect is applied:

- **Classic** (default): Zenium applies the effect from its own process. Nothing else is needed.
  Because it works from outside Helium, the glass layer can lag slightly behind when you move the window fast.
- **Windhawk** (new in 1.1, experimental): the same technique runs inside Helium as a
  [Windhawk](https://windhawk.net) mod, so the glass moves with the window without delay and no patched
  shortcut is needed. Click *Copy code* in Zenium, create a new mod in Windhawk, paste the code, compile and
  enable it, then restart Helium. Zenium keeps controlling the mod's settings. The mod source is in
  [`windhawk/zenium-glass.wh.cpp`](windhawk/zenium-glass.wh.cpp).

Both modes use the same color-key method, so they have the same limits (see below).

## Start page extension (optional)

The folder [`extension/`](extension/) contains *Tab Manager & Start Page*, a Manifest V3 extension for Helium
(English or German UI): a customizable start page (background, clock, search, bookmarks, shortcuts, notes), pinned tabs
that return to their start URL, tab sorting by category and picture-in-picture. Its background type
*Durchsichtig (mit Zenium-Glas)* fills the page with the tab bar color so Zenium turns it into glass, and its
title carries the start page marker described below. Install: `helium://extensions` → Developer mode →
*Load unpacked* → select the `extension` folder. Details in [`extension/README.md`](extension/README.md).

## Start page only

*Glass > Only on the start page* (new in 1.5) keeps the glass in the page area only while the active tab is your
start page. On other pages an opaque layer in the tab bar color sits behind exactly the visible web contents
(Chromium's `Chrome_RenderWidgetHostHWND` child windows, rounded by 8 DIP like Helium's content corners), so
the tab bar and the frame around the page stay glass in every Helium layout (classic, dynamic, vertical,
compact), also with split view, side panel or docked DevTools.
Zenium recognizes the start page by two invisible characters at the end of its page title:
U+2063 U+2060 (in HTML: `<title>New Tab&#x2063;&#x2060;</title>`). Chromium copies the tab title into the
window title, so Zenium sees the change the moment you switch tabs, without screen capture or a connection
to the page. Glass in the page turns on at once; covering waits about 70 ms, so the start page never flashes
opaque while the next page is still being drawn. In Windhawk mode the mod does the same inside Helium.

Any new-tab page can use this: add the two characters to its `<title>`. Pages without them stay opaque.
A window with a custom name (*Name window…*) never shows page glass in this mode, because its title no
longer follows the tab.

## How it works (short)

- **Glass:** Helium's tab bar color is made transparent with a color key, and a blurred glass layer is placed
  directly behind the Helium window. Mouse clicks on the see-through parts are passed back to Helium.
  Content that has exactly the tab bar color also becomes see-through. That is a limit of the method.
- **Media player:** reads what is playing from the Windows media controls (the same source as the Windows
  volume flyout), so it also works with Spotify and other apps. The volume control changes the app's volume
  in the Windows volume mixer. For Helium that means all of Helium, not a single tab.
- **Placement with tabs on top:** Zenium asks Windows UI Automation (the accessibility interface) where
  Helium's tabs, buttons and address bar are. It only reads their positions and types, never tab titles,
  URLs or page content, and only while the player is shown. It re-checks only when the window size, the
  layout or the number of tabs changes.

## Known limits

- **Windows only.** Zenium uses Win32 and DWM APIs; there is no macOS or Linux version.
- **Color key:** anything inside Helium (also page content) that has *exactly* the tab bar color becomes
  see-through. Pick a tab bar color that rarely appears on web pages.
- **Edge fringes:** Chromium smooths the edges of text, icons and rounded tabs by mixing them with the tab
  bar color. A color key is all-or-nothing per pixel, so these mixed pixels stay visible as thin fringes,
  especially when the glass color is very different from the tab bar color. A tab bar color close to the
  glass color (for example with a Chrome theme) and a higher tint make them less visible.
- Real Mica/Acrylic directly on Helium (without a color key) is not possible from outside, because Chromium
  paints its window fully opaque.
- No glass in fullscreen (video, F11).
- **Drag and drop (Classic mode):** see-through spots let the mouse pass to Zenium's layer behind Helium. Clicks
  and hover are handed on, but drag and drop is not: Windows asks the window under the mouse directly, so
  dragging a bookmark onto a folder only works over its icon or text, not over the see-through background.
  A process outside Helium cannot hand a drag on to Helium. The Windhawk mode (mod 1.1.3+) fixes this
  from inside Helium and keeps the glass while dragging.
- The media player volume changes all of Helium in the Windows mixer, not a single tab.

## Privacy

Zenium has no network access and collects nothing. It only writes:

- `%APPDATA%\Zenium\` (`glass.ini`, `media.json`, `app.ini`, and `audio.log` if no mixer session was found)
- the autostart entry `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\Zenium` (only if you turn it on)
- Helium shortcuts, only if you turn on *Adjust shortcuts* (turning it off restores them)

Two troubleshooting switches write files next to `Zenium.exe`, only when you start it with them:
`--log` writes `zenium-log.txt` (window sizes and placement decisions), `--diag` writes `zenium-diag.txt`
plus two images of Helium's top bar. These images show your open tabs, so look at them before sharing.

## Uninstall

1. Turn off *Adjust shortcuts* and *Start with Windows* under *General* (if you used them).
2. Quit Zenium (tray menu › *Quit Zenium*). Helium is restored right away.
3. Delete `Zenium.exe` and the folder `%APPDATA%\Zenium`.

## Build from source

Rust with the `x86_64-pc-windows-gnu` target and MinGW-w64 (`x86_64-w64-mingw32-windres` for the icon and
version resource):

```
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

The target is also set in `.cargo/config.toml`, so a plain `cargo build --release` works too.
The result is `target/x86_64-pc-windows-gnu/release/Zenium.exe`. On Linux, install `gcc-mingw-w64-x86-64`.
On Windows, use MSYS2/mingw-w64.

Project layout: `glass/` (glass effect library), `media/` (media player library), `app/` (tray app and
settings window). The two libraries are independent of each other.
`windhawk/` holds the Windhawk mod; it is embedded into `Zenium.exe` at build time.

## License

Zenium is licensed under the [PolyForm Noncommercial License 1.0.0](LICENSE).
You may use, change and share it for any **noncommercial** purpose, as long as you keep the license and the
`Required Notice:` line. Commercial use is not allowed.
Note: because of the noncommercial clause, this is *source-available*, not "open source" in the OSI sense.

Zenium.exe includes third-party components (Rust crates, the Rust standard library and the MinGW-w64
runtime) under their own permissive licenses, listed in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt).
