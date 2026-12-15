<!-- SPDX-License-Identifier: Apache-2.0 -->
# PointHand design system

PointHand looks and behaves like a Windows 11 app: Fluent 2 controls, Segoe UI Variable, a brand ramp built from PointHand indigo, light, dark and high-contrast themes that follow Windows. This page says where each piece lives and the rules every UI change follows. The release gate is in `docs/ui-quality-checklist.md` (added in P2b-4).

## Where things live

| What | Where |
| :--- | :--- |
| Tokens (colour, type, spacing, radii, elevation, motion) | `src/theme/tokens.ts` |
| Per-theme palettes and the `--ph-*` CSS variables | `src/theme/cssVariables.ts` |
| Generated CSS for the variables | `src/theme/theme.css` (run `bun run theme:css`; a test fails if it is stale) |
| Fluent UI v9 themes | `src/theme/themes.ts` |
| Theme choice, Windows tracking, provider | `src/theme/PointHandThemeProvider.tsx`, `useSystemTheme.ts`, `preference.ts` |
| Component catalogue (Ladle) | `src/**/*.stories.tsx`; `bun run catalog` (dev) / `bun run catalog:build` |

## Rules

1. **Only tokens.** Components never use raw hex/rgb colours or px font sizes. In CSS use `var(--ph-color-…)` or, for translucency, `rgb(var(--ph-rgb-…) / 0.1)`. In Tailwind use the theme colours (`bg-surface-base`, `text-text-primary`, `bg-primary/20`), which point at the same variables. In React use Fluent controls; they read the Fluent theme. P2b-4 adds a lint rule for this; until then the remaining raw colours in TSX are tracked as P2b-2 work.
2. **Fluent first.** Buttons, inputs, dropdowns, switches, radios, message bars, dialogs and menus come from `@fluentui/react-components`; icons from `@fluentui/react-icons` (import each icon by name so unused ones are tree-shaken).
3. **Tailwind is for layout only** (flex/grid, gaps, sizes, positioning). It stays because the existing views are written with it and rewriting all of them in one go is risky; its colour utilities are bound to the PointHand variables, so they theme correctly. New components should not add Tailwind colour classes.
4. **Every screen works in light, dark and high contrast.** The app follows Windows by default (`prefers-color-scheme`), switches live when Windows changes, and lets the user pin Light or Dark in Settings → Display → Appearance. A Windows contrast theme (`forced-colors: active`) always wins; WebView2 then forces the user's system colours.
5. **Motion respects Windows.** Use `--ph-duration-*` (83 / 167 / 250 / 333 ms) and `--ph-ease-*`. Animate only `transform` and `opacity`. When Windows "Animation effects" is off (`prefers-reduced-motion`) animations collapse to instant (global rule in `theme.css`; `data-reduced-motion` on `<html>` for JS).
6. **Contrast is tested.** Unit tests check WCAG AA (4.5:1) for text, secondary text, accent text, status colours and text on accent fills in light and dark, and 7:1 in high contrast.

## Tokens

**Brand** (logo brief): indigo `#3B2BE0`, cyan `#19D3F0`, amber `#FFB020`, coral `#FF4D5E`, dark `#0E0F1A`, light `#F6F7FB`.

**Brand ramp:** 16 Fluent steps (10–160) generated from indigo (step 80) by mixing toward the brand dark and toward white in linear light. Light theme fills use step 80; dark theme fills use step 90 and text/links use 120–130 for contrast.

**Semantic colours:** success, warning, danger, info per theme (`tokens.ts` → `semantic`).

**Type:** Segoe UI Variable Text below 20 px, Segoe UI Variable Display from 20 px. Ramp: Caption 12/16, Body 14/20, Body strong 14/20 semibold, Subtitle 20/28 semibold, Title 28/36 semibold. Monospace: Cascadia Code.

**Spacing:** 4 px grid (4, 8, 12, 16, 20, 24, 32, 40, 48).

**Radii:** controls 4, cards and flyouts 8, large surfaces 12, windows 8.

**Elevation:** Fluent shadow levels 2, 4, 8, 16, 28, 64 (`--ph-shadow-N`), lighter in light theme.

**Motion:** 83 / 167 / 250 / 333 ms; decelerate `cubic-bezier(0,0,0,1)` for entering, accelerate `cubic-bezier(1,0,1,1)` for leaving, standard `cubic-bezier(0.55,0.55,0,1)` for moves.

## Window surfaces

- **Backdrops:** Settings asks for **Mica**, the ask bar and minibar ask for **Acrylic** (`PointHandThemeProvider material=…`). The Rust command `apply_window_material` (`src-tauri/src/window_materials.rs`) draws it only on Windows 11 (Acrylic from 22H2, build 22621), when Windows "Transparency effects" is on, when Settings → Display → Transparency effects is on, and never in a contrast theme. It returns what it actually drew and the page sets `data-material` on `<html>`; surfaces use `--ph-surface-window` (solid, 72 % for Acrylic, transparent for Mica). An earlier version of the app removed blur because it flickered on some GPUs, so the solid surface is always the fallback and the switch is the escape hatch.
- **Corners:** `DWMWA_WINDOW_CORNER_PREFERENCE = ROUND` on every PointHand window (Windows 11; ignored on Windows 10).
- **Title bar:** Settings keeps the native Windows title bar, so caption buttons, snap layouts (hover on Maximise) and dark/light caption colours are the system's own; the page sets the window theme to the user's choice. A drawn title bar would have to re-implement snap layouts by hand.
- **Navigation:** Settings uses a left navigation view (vertical tab list, arrow keys move, selection pill), content max width 640 px.
- **Tray:** native Windows menu (Tauri `Menu`), follows the system theme.
- **Placement:** Settings reopens where it was closed, per monitor, clamped back on screen if that monitor is gone (`tauri-plugin-window-state`, main window excluded). The ask bar is placed next to the active window/caret each time and is per-monitor DPI aware.

## References

- Fluent 2 design language: https://fluent2.microsoft.design/
- Fluent UI React v9 theming: https://react.fluentui.dev/?path=/docs/concepts-developer-theming--docs
- Windows 11 typography: https://learn.microsoft.com/windows/apps/design/signature-experiences/typography
- Windows 11 geometry: https://learn.microsoft.com/windows/apps/design/signature-experiences/geometry
- Windows motion timing and easing: https://learn.microsoft.com/windows/apps/design/motion/timing-and-easing
- Mica and Acrylic: https://learn.microsoft.com/windows/apps/design/style/mica, https://learn.microsoft.com/windows/apps/design/style/acrylic
- Tauri window effects: https://v2.tauri.app/reference/javascript/api/namespacewindow/ ; window-vibrancy: https://docs.rs/window-vibrancy
- Contrast themes: https://learn.microsoft.com/windows/apps/design/accessibility/high-contrast-themes
