// Pure token definitions (no Svelte, no DOM): colour roles, shapes, type scale, motion springs. This is the entry
// point `@kit/ui/tokens` that build tools (`@kit/tokens`, Node scripts) import without a Svelte compiler.
export * from './motion/spring';
export * from './tokens/color';
export * from './tokens/shape';
export { DEFAULT_THEME, type ThemeConfig, type ThemeMode, themeCss } from './tokens/theme';
export * from './tokens/type';
