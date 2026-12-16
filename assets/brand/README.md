# PointHand brand assets (logo B: the cursor-hand monogram)

A mouse-pointer arrow whose body forms a "P", with a cyan "live" dot at the tip. The SVGs here are the sources; every PNG and ICO is generated from them by `node scripts/brand/build-icons.mjs` (it drives `tauri icon`), so edit the SVG and rerun the script instead of editing PNGs.

| File | Use |
| --- | --- |
| `pointhand-icon.svg` | App, installer and Store icons (indigo #3B2BE0, white, cyan #19D3F0) |
| `pointhand-icon-light.svg` / `-dark.svg` | On light (#F6F7FB) and dark (#0E0F1A) surfaces |
| `pointhand-icon-high-contrast.svg` | High-contrast themes: black and white only |
| `pointhand-mark.svg` | The mark alone, transparent background |
| `tray-white.svg` / `tray-black.svg` | Monochrome tray glyphs for dark and light taskbars |

Generated: `app/src-tauri/icons/*` (ICO with 16–256 px, Store tiles, PNGs), `app/src-tauri/icons/tray/*.png`, `assets/brand/png/*`, `assets/logo.png`, `assets/logo-black.png` and `app/public/pointhand-logo.png`.
