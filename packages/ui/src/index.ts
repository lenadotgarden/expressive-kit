// @kit/ui public API. Import the stylesheet once: `import '@kit/ui/styles.css'`.

export * as calendar from './calendar';
export { default as Avatar } from './components/Avatar.svelte';
export { default as Badge } from './components/Badge.svelte';
export { default as BottomSheet } from './components/BottomSheet.svelte';
// components
export { default as Button } from './components/Button.svelte';
export { default as ButtonGroup } from './components/ButtonGroup.svelte';
export { default as Card } from './components/Card.svelte';
export { default as Checkbox } from './components/Checkbox.svelte';
export { default as Chip } from './components/Chip.svelte';
export { default as DatePicker } from './components/DatePicker.svelte';
export { default as Dialog } from './components/Dialog.svelte';
export { default as Divider } from './components/Divider.svelte';
export { default as EmptyState } from './components/EmptyState.svelte';
export { default as Fab } from './components/Fab.svelte';
export { default as FabMenu, type FabMenuItem } from './components/FabMenu.svelte';
export { default as IconButton } from './components/IconButton.svelte';
export { default as ListItem, type SwipeAction } from './components/ListItem.svelte';
export { default as LoadingIndicator } from './components/LoadingIndicator.svelte';
export { default as Menu, type MenuItem } from './components/Menu.svelte';
export { default as NavigationBar, type NavItem } from './components/NavigationBar.svelte';
export { default as NavigationRail } from './components/NavigationRail.svelte';
export { default as NumberDisplay } from './components/NumberDisplay.svelte';
export { default as ProgressCircular } from './components/ProgressCircular.svelte';
export { default as ProgressLinear } from './components/ProgressLinear.svelte';
export { default as Radio } from './components/Radio.svelte';
export { default as SearchBar } from './components/SearchBar.svelte';
export { default as SearchView } from './components/SearchView.svelte';
export { default as SegmentedControl, type Segment } from './components/SegmentedControl.svelte';
export { default as Sheet } from './components/Sheet.svelte';
export { default as SideSheet } from './components/SideSheet.svelte';
export { default as Skeleton } from './components/Skeleton.svelte';
export { default as Slider } from './components/Slider.svelte';
export { default as SnackbarHost } from './components/SnackbarHost.svelte';
export { default as SplitButton } from './components/SplitButton.svelte';
export { default as SwipeRow, type SwipeRowAction } from './components/SwipeRow.svelte';
export { default as Switch } from './components/Switch.svelte';
export { default as Tabs, type TabItem } from './components/Tabs.svelte';
export { default as TextField } from './components/TextField.svelte';
export { default as TimePicker } from './components/TimePicker.svelte';
export { default as Tooltip } from './components/Tooltip.svelte';
export { default as TopAppBar } from './components/TopAppBar.svelte';
export { type ToastOptions, toast, toasts } from './components/toast.svelte';
export { type HapticKind, haptic, haptics, setHapticsBackend } from './haptics';
export { default as Icon } from './icons/Icon.svelte';
export { ICON_NAMES, type IconName } from './icons/names';
export { DEFAULT_UI_LABELS, setUiLabels, type UiLabels, uiLabels } from './labels.svelte';
export { coverRadius, magnetic, press, ripple, sparkPattern, stagger, staggerDelays } from './motion/actions';
export {
  initMotion,
  MotionSettings,
  motion,
  type ReduceSetting,
  SPEED_MAX,
  SPEED_MIN,
} from './motion/settings.svelte';
// motion
export * from './motion/spring';
export { afterTransition, viewTransition } from './motion/view-transition';
export { animateSpring, tokenDuration, whenDone } from './motion/waapi';
export { computePosition, type Placement } from './overlay/floating';
export { openOverlay, overlayDepth, settleOverlays } from './overlay/history';
export { overlayHistory, stepHistory } from './overlay/history.svelte';
export { tooltip } from './overlay/tooltip';
export { viewport } from './overlay/viewport.svelte';
// shapes + icons
export { getMorph, type MaterialShapeName, SHAPE_NAMES, shapePath, shapeStatic } from './shapes/morph';
export { default as ShapeMorph } from './shapes/ShapeMorph.svelte';
export { detectSupport, support } from './support';
// tokens
export * from './tokens/color';
export * from './tokens/shape';
export {
  applyTheme,
  DEFAULT_THEME,
  THEME_BOOTSTRAP,
  type ThemeConfig,
  type ThemeMode,
  themeCss,
} from './tokens/theme';
export { initTheme, rethemeAnimated, theme } from './tokens/theme.svelte';
export * from './tokens/type';
export { type Bar, default as BarChart } from './viz/BarChart.svelte';
export { default as ColorSwatch } from './viz/ColorSwatch.svelte';
export { type LogCell, logCalendarCells, monthOf, shiftMonth } from './viz/calendar-cells';
export { burst, burstPlan, type FloatChipOptions, floatChip, floatPlan } from './viz/celebrate';
export { default as DotProgress } from './viz/DotProgress.svelte';
// data visualisation and generic composites
export { default as Heatmap } from './viz/Heatmap.svelte';
export { default as LogCalendar } from './viz/LogCalendar.svelte';
export { DEFAULT_LADDER, heatLevel, heatmapGrid, nextMilestone, sinceShort, sparkPath } from './viz/logic';
export { default as SettingsGroup } from './viz/SettingsGroup.svelte';
export { default as ShapePicker, type ShapePickerItem } from './viz/ShapePicker.svelte';
export { default as Sparkline } from './viz/Sparkline.svelte';
export { default as StatTile } from './viz/StatTile.svelte';
