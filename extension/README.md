# Tab Manager & Start Page

Extension for Helium (and other Chromium browsers, Manifest V3). The interface is available in **English** (default for new installs) and **German**. Switch it under
Settings → Language; the page reloads. Existing installs from before version 1.10.0 stay on German.

## Install / update

1. Unzip (keep the folder, the browser loads the files from there).
2. Open `helium://extensions` in Helium and turn on **Developer mode**.
3. **Load unpacked** → select the `helium-tab-manager` folder (in the Zenium repository it is called `extension`).
   To update: replace the old files in the folder and click ↻ (Reload) on the extensions page.
   Your settings are kept.

## Start page

Everything is set up directly on the start page: in a new tab, move the mouse to the **bottom right corner**
and click the slider icon (or use "Customize start page …" in the extension popup).

In edit mode:
- **Click and drag elements** to move them. They snap to the edges, the center and other elements
  (hold Alt to move freely). Arrow keys move in small steps, with Shift in large steps.
- The **toolbar** above the selected element: smaller, larger, hide, settings.
- **Esc** or "Done" ends editing.

Elements (each can be turned on and off, also with the switches in the popup):

| Element | Settings |
|---|---|
| Background | automatic light/dark, color, gradient, own image (upload) or image URL, see-through (with Zenium glass); image fit, blur, dimming |
| Appearance | color scheme, text and accent color, font, glass/solid backing with opacity and blur, opacity of menus and panel, corner radius, text shadow, edge margin |
| Clock | 12/24 h, seconds, date format, language, own font, size, weight, letter spacing, color, opacity |
| Greeting | "Good morning/afternoon/evening, Name", text freely editable (`{greeting}` and `{name}` placeholders) |
| Search | browser default search or Google/DuckDuckGo/Bing/Ecosia/Startpage/Brave/Perplexity/custom URL, open addresses directly, suggestions from bookmarks and recent searches/visited pages, below the search field optionally recent searches, recently visited pages or both (reachable with Tab), width |
| Bookmarks bar | docked top/bottom or free, any folder, icon + name / icons only / names only, folders as menus, » overflow |
| Quick access | most visited pages or own links, count, columns, shape, names |
| Recent searches | tiles like quick access or a list, horizontal or vertical, set columns/rows yourself or fit them automatically to a resizable frame; source: searches from the start page, additionally searches from the browser history, or recently visited pages (optionally only one per domain) |
| Notes | saved automatically, resize by dragging |

Every element also has its own **opacity** and, if wanted, its own **backing opacity**.

**Recent searches:** searches made with the start page's search field are remembered. With the source
"Searches: additionally from the browser history", searches from the address bar appear too
(Google, Bing, DuckDuckGo, Ecosia, Startpage, Brave, Perplexity, Kagi, Yahoo, Qwant, YouTube; last 30 days). For this
the browser asks once for the "read history" permission; the data stays on the computer. Remove entries with the ×
on hover, the whole list under "Customize → Recent searches".

Under "Layout & backup" you can reset positions and export all settings (including notes and
image) to a file and import them again.

## Tab features (each can be switched on/off in the popup or the settings)

- **Reset pinned tabs**: if you close a pinned tab, it comes straight back pinned, at the same place, on its start URL
  (the URL it had when it was pinned).
  To really close it: right click → "Unpin", the "Close for real" button in the popup or a
  keyboard shortcut of your own.
- **Pinned tabs are kept permanently, also with several windows**: if you close a window with pinned tabs while other
  windows stay open, its pinned tabs move to the last active window after about 2 seconds (no duplicates). If the
  browser does not restore a window at startup (for example because it was closed on its own before quitting), the
  extension recreates the missing pinned tabs. A pinned tab is only removed for good with "Unpin" or "Close for real".
- **Reset at browser start**: after every browser restart all pinned tabs are back on their start URL. This also
  happens when the extension is reloaded or updated.
- **Reset all pinned tabs** at any time with a button: in the popup ("Gepinnte Tabs zurücksetzen"), in the settings
  ("Alle zurücksetzen") or with a keyboard shortcut of your own. Start URLs can also be changed one by one there.
- **Sort tabs**: by category, then name (domain). Pinned tabs stay as they are. Categories are set in the settings.
- **Tab groups per category**: creates one tab group per category when sorting. Your own groups are left alone.

**See-through (with Zenium glass)** ("Durchsichtig (mit Zenium-Glas)"): the page is filled with exactly the tab bar
color (RGB input or eyedropper). It only becomes see-through when Zenium runs with exactly this color as its color key:
Zenium turns every pixel of this color into a hole in the window, with the acrylic glass behind it. Without Zenium it is
just an area in the tab bar color. Dimming is off in this mode. Semi-transparent tiles stay visible as tinted areas,
text directly on the background can get slight color fringes.

## Picture-in-picture (since 1.7.0)

- **Alt+P** moves the playing video of the current tab into a floating window, Alt+P again closes it. If nothing is playing, it takes the largest video on the page.
- The **popup button "Bild-in-Bild"** and **right click on a video → "Bild-in-Bild"** do the same.
- Pages that block PiP with `disablepictureinpicture` are unblocked.
- **Picture-in-picture on tab switch** (settings, off by default): asks for access to all sites when turned on and then tells Chromium on every page that it supports picture-in-picture. Opening it on tab switch is done by the browser itself; whether Helium allows this for normal videos depends on the Chromium version and the site setting "Automatic picture-in-picture".
- Limits: an extension may only open PiP after a key press or click. Without the automatic access, Alt+P does not reach videos in embedded third-party frames (for example a YouTube embed on another site); with automatic PiP turned on it does.

## Zenium look (since 1.8.0)

Popup, settings page, menus, toolbar and customize panel look like Zenium and the Windows 11 settings: same colors (#202020 / #2B2B2B dark, #F3F3F3 / #FBFBFB light), cards with radius 6, buttons and fields with radius 4, on/off switches, Segoe UI Variable and Segoe Fluent icons.
The settings page has a navigation on the left like the Zenium window.
The accent color is the start page's (Appearance → accent color) and also applies to the popup and settings.
In the customize panel under "Darstellung" (appearance), **Zenium-Stil → Übernehmen** (Zenium style → apply) sets the start page's accent, font, corners and acrylic glass to Zenium's values. Background (also see-through with Zenium glass) and elements stay unchanged.

## No overlapping in a small window (since 1.9.1)

If the window gets too small, clock, search, quick access and so on do not overlap: all freely placed elements shrink evenly (down to 30 %), their positions stay. Your preferred position and size are always what is saved.
On by default, can be turned off in the customize panel (appearance) and on the settings page (start page).
Optional "Dabei zuerst ausweichen" (move aside first, off by default): the elements first move apart and only shrink if that is not enough.

## Language (since 1.10.0)

English is the default for new installs; German is available under Settings → Language. Texts are written in
German in the source and translated by `i18n.js` (dictionary in `i18n-en.js`), so German needs no translation
step. The extension name and shortcut descriptions follow the browser language (`_locales/`). Switching the
language also switches text defaults that still have the old default (category list, "Other"/"Sonstiges",
greeting template, search placeholder). Your own texts are kept. The date format of the clock has its own
language setting on the start page.

## Keyboard shortcuts

`Alt+Shift+S` (sort), `Alt+Shift+R` (reset pinned tab).
Assign more under `helium://extensions/shortcuts`.

## Limits

- The extension **replaces** the default start page. An extension cannot control the browser's real address bar and
  bookmarks bar. The bar and the search field here are rebuilt on the start page.
- When a new tab opens, the browser often puts the focus in the address bar. Then the cursor only goes to the search
  field after a click.
- Bookmarklets (`javascript:` bookmarks) do not work on this page.

## Detection by Zenium (since 1.9.2)

The start page title ends with two invisible characters (U+2063 U+2060). Helium copies the tab title into the window
title; this is how Zenium, with "Only on the start page" turned on, knows that the start page is open and shows the glass
in the page area only then. Nothing of this is visible in the tab.
