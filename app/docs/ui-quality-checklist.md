# UI quality checklist

Use this list before opening a pull request that changes anything you can see in the app. Items marked **(CI)** are checked automatically.

## Colour and type
- [ ] Colours come from design tokens (`--ph-color-*`, `--ph-rgb-*`, Fluent tokens). There are no raw hex or `rgb()` values and no Tailwind palette classes such as `bg-amber-500`. **(CI: `scripts/check-ui-tokens.mjs`, part of `bun run lint`)**
- [ ] New colour pairs meet WCAG AA in light and dark and AAA in high contrast. **(CI: token contrast tests)**
- [ ] Text uses the Fluent type ramp (Segoe UI Variable). Don't add new pixel font sizes.

## Themes and materials
- [ ] Check the screen in light, dark and a Windows contrast theme (Settings → Accessibility → Contrast themes).
- [ ] With **Transparency effects** off, every surface is solid and readable.
- [ ] Add or update a Ladle story (`bun run catalog`), including empty and error states. Use `ThemeColumns` to show all three themes side by side.

## Keyboard and screen readers
- [ ] You can reach and use everything with the keyboard alone. Focus is always visible (the global `:focus-visible` ring).
- [ ] Escape closes the innermost layer first (dialog, then overlay).
- [ ] Status changes are announced (`role="status"`). Confirmations use `role="alertdialog"` with the safe choice focused by default.
- [ ] No axe violations. **(CI: `src/__tests__/a11y.test.tsx`; add new surfaces to it)**
- [ ] Try it with Narrator (Win+Ctrl+Enter) on real Windows.

## Words
- [ ] Every visible string goes through `t()`, with English in `src/i18n/en.ts` and Turkish in `src/i18n/tr.ts`. **(CI: both catalogues have the same keys and placeholders)**
- [ ] Turkish text fits; it is often about 30 % longer. Use `upper()` for Turkish casing, never `toUpperCase()`.
- [ ] Use plain verbs and say what happens. Avoid jargon.

## Motion and performance
- [ ] Animations respect **Reduce motion** (`MotionConfig reducedMotion="user"`, `data-reduced-motion`).
- [ ] In a development build, open the frame meter with **Ctrl+Shift+P**. Animations stay near 60 fps, and the slowest frame stays under 32 ms on an Iris Xe laptop.

## Shortcuts
- [ ] New shortcuts appear in the Ctrl+/ dialog and don't clash with the existing ones.
