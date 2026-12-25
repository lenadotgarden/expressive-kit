# @kit/ui

Material 3 Expressive design system for the kit. Svelte 5 (runes) + TypeScript, no CSS framework.
Springs drive every motion, shapes morph, colour is generated from one seed.

```sh
npm run gallery -w @kit/ui     # dev server on :5180 (all components, theme/seed/dark/motion/RTL controls)
npm run build  -w @kit/ui      # gallery build (core JS ~64 KB gzip, `npm run budget` enforces < 120 KB)
npm run check|test|e2e -w @kit/ui
npm run icons -w @kit/ui       # re-subset Material Symbols from scripts/icons.txt
```

## Using it

```ts
import '@kit/ui/styles.css'; // tokens, base, controls, fonts
import { initTheme, initMotion, theme, Button } from '@kit/ui';
initTheme();
initMotion(); // start applying + persisting
theme.seed = '#2ea043'; // reactive: the whole app re-themes (or `rethemeAnimated({ seed })` for a cross-fade)
```

No flash: add the `kitTheme()` Vite plugin (`@kit/ui/vite-plugin`); it inlines the scheme CSS and a ~600 B bootstrap that sets `data-theme` before first paint.

## Foundations

| Area    | Where                                              | Notes                                                                                                                                                                                                                                                                    |
| ------- | -------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Colour  | `tokens/color.ts`, `theme.svelte.ts`               | seed -> HCT -> `SchemeVibrant` (spec 2025); other variants selectable. All text roles tested >= 4.5:1 for 11 seeds x light/dark. Named accents harmonised to the seed. The reactive `theme` object (seed, variant, contrast, mode) re-themes at runtime and persists. |
| Type    | `tokens/type.ts`, `styles/type.css` (generated)    | Roboto Flex axes wght/wdth/opsz/GRAD; M3 scale + `-emph` variants. `NumberDisplay` animates weight/width.                                                                                                                                                                |
| Shape   | `tokens/shape.ts`, `shapes/morph.ts`, `ShapeMorph` | 35 M3E shapes via `@kyralabs/m3e-shapes`, Morph cached per pair, clip-path morph. Corner tokens `--md-sys-shape-corner-*`.                                                                                                                                               |
| Motion  | `motion/`                                          | `spring.ts` solver + `springToLinear` -> CSS `linear()`; schemes expressive/standard; `motion` setting (reduce: system/on/off, speed 0.25-2x, persisted). Actions: `press`, `ripple` (sparkle), `stagger`, `magnetic`. `viewTransition()` helper.                        |
| Haptics | `haptics/`                                         | `haptic('tick'                                                                                                                                                                                                                                                           | 'light' | 'confirm' | 'heavy' | 'success' | 'error')`; `navigator.vibrate`backend,`setHapticsBackend()` for Tauri, no-op elsewhere. |
| Icons   | `icons/Icon.svelte`, `scripts/icons.txt`           | Subsetted Material Symbols Rounded variable font; FILL and wght animate on state; `mirror` for RTL.                                                                                                                                                                      |

## Catalogue

Core: Button (5 variants, 5 sizes, round/square, toggle), IconButton (tooltip from `label`, long-press hint on touch, `shortcut`), ButtonGroup (standard, connected), SplitButton, Fab, FabMenu, Chip (assist/filter/input/suggestion), Card, ListItem (swipe actions), Checkbox, Radio, Switch, Slider, TextField, SearchBar, SearchView, Tabs, SegmentedControl, NavigationBar, NavigationRail, TopAppBar, Dialog, BottomSheet, SideSheet, Sheet (bottom sheet on compact windows, dialog or side sheet from 840 px), SnackbarHost + `toast()`, Menu, Tooltip, ProgressLinear/Circular (wavy), LoadingIndicator, Badge, Avatar, Divider, Skeleton, EmptyState, DatePicker, TimePicker.

Data and composites: Heatmap, LogCalendar, BarChart, Sparkline, StatTile, DotProgress, SettingsGroup, ColorSwatch, ShapePicker. App-specific composites (rings, streaks, XP, achievements) are NOT here: they live in the apps.

## API sketch

```svelte
<Button variant="tonal" size="m" shape="square" toggle bind:selected onclick={save}>Save</Button>
<IconButton icon="favorite" label="Favourite" toggle />
<Heatmap data={{ '2026-12-19': 3 }} />
toast({ message: 'Done', actionLabel: 'Undo', onaction: undo })
```

Every component takes `class`, forwards native attributes where it makes sense, and exposes state as `data-*` attributes (`data-pressed`, `data-selected`, `data-state`, `data-size`, `data-variant`).

## Motion rules

1. Spatial changes (position, size, shape) use the spatial springs and may overshoot; colour/opacity use effects springs and never do.
2. Feedback springs settle < 600 ms (tested). Press = 110 ms minimum so a tap is always visible.
3. Animate only `transform`/`scale`/`translate`/`rotate`, `opacity`, `clip-path`, `border-radius` on small boxes. No layout properties. Swipe uses the individual `translate`/`scale` properties.
4. Reduced motion (system or setting): overshoot removed, loops stop, ripple off; colour/opacity feedback stays. `html[data-motion]` reflects it.
5. Every animation is cancellable (WAAPI `cancel()` on destroy/interrupt) and re-targets from the current value.
6. Feature-detect `corner-shape`, `interpolate-size`, anchor positioning, View Transitions, `linear()`; each has a fallback (see `support.ts`).
7. A missed goal is never red; red is for validation errors only.

## Accessibility and testing

48 px touch targets (visual size may be smaller, the hit area is not), visible `:focus-visible` ring, roving tabindex in Tabs/Menu/Radio, native `<dialog>` for modals, axe-core clean on every gallery page (light and dark).
Vitest: spring solver vs brute force, `linear()` error, contrast, scheme snapshot, shape morph, floating positioning, calendar, logic, component behaviour. Playwright (32 tests): every page at 360 px (console, overflow, touch targets, axe), plus flows (theme, seed, reduced motion, dialog, menu, RTL, no-flash HTML).
Chromium path comes from `CHROMIUM_PATH` (default: the host wrapper).

## Strings and overlays

- **No English in a French UI.** Built-in strings (close buttons, month steppers, "Expand navigation", heatmap legend, sheet handle...) live in `labels.svelte.ts` with English defaults for the gallery. An app calls `setUiLabels({...})` from an effect so they follow its language; every component also has a prop that wins (`closeLabel`, `prevLabel`, `lessLabel`...).
- **Charts** (`BarChart`): the plot is one focusable group (arrow keys, Home/End, Escape), a tooltip shows the value on hover, touch and focus, a visually hidden table is the text alternative and a live region announces the active value. Pass `strings` (hint, table headers) and `describe` (tooltip text) from the app for i18n; `interactive={false}` for a chart inside a button (silent, hidden). The reference line is a legend above the bars, never on top of a value. `BottomSheet fit` sizes the sheet to its content.
- **`Sheet`** is the one overlay API for forms and detail: `compact="bottom" | "fullscreen"` below 840 px, `expanded="dialog" | "side"` above (`viewport.expanded` is the reactive window class). Use it instead of `BottomSheet` in screens, so desktop never shows a phone sheet floating on a 1440 px scrim.
- **Tooltips**: every `IconButton` shows its `label` (or `tip`, plus `shortcut`) on hover and focus, and on touch after a press and hold (the click that follows is swallowed).
- **Grids** (`Heatmap`, `LogCalendar`): `role=grid`, one tab stop (roving tabindex), arrows move, Home/End/PageUp/PageDown jump. The heatmap is exempt from the 48 px rule through `data-touch-exempt` because it is keyboard-reachable as a grid.
- **Hit area**: `.hit` adds a 48 px `::after`; a visual under 48 px is fine, a hit area under 48 px is not (the e2e `visual-part1` spec measures both).

## Adding a component

1. `src/components/Name.svelte` (or `src/kit/`): `$props()`, `class`, `data-*` state, logical CSS properties (RTL), `use:press` / `use:ripple` where it is pressable, tokens only (`var(--md-sys-color-*)`, `--m3e-motion-*`, `--md-sys-shape-corner-*`).
2. Export it from `src/index.ts`.
3. Add all states side by side on a gallery page (`gallery/pages`), including disabled, focus and RTL where it matters.
4. Add a Vitest case for behaviour and logic; the Playwright smoke picks the page up automatically.
5. `npm run check && npm run lint && npm test && npm run build && npm run e2e`, then look at 390 px and 1440 px, light and dark.
