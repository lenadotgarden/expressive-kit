/** Corner tokens in px (M3 Expressive, Compose ShapeTokens). `full` is a large number, not 50 %. */
export const CORNER = {
  none: 0,
  'extra-small': 4,
  small: 8,
  medium: 12,
  large: 16,
  'large-increased': 20,
  'extra-large': 28,
  'extra-large-increased': 32,
  'extra-extra-large': 48,
  full: 9999,
} as const;
export type CornerToken = keyof typeof CORNER;

export type ControlSize = 'xs' | 's' | 'm' | 'l' | 'xl';
export const SIZES: readonly ControlSize[] = ['xs', 's', 'm', 'l', 'xl'];

/** Button / icon-button size table (design-m3e.md 1.3). */
export const BUTTON_SIZES: Readonly<
  Record<
    ControlSize,
    {
      height: number;
      icon: number;
      padX: number;
      gap: number;
      square: CornerToken;
      pressed: CornerToken;
      outline: number;
    }
  >
> = {
  xs: { height: 32, icon: 20, padX: 12, gap: 4, square: 'medium', pressed: 'small', outline: 1 },
  s: { height: 40, icon: 20, padX: 16, gap: 8, square: 'medium', pressed: 'small', outline: 1 },
  m: { height: 56, icon: 24, padX: 24, gap: 8, square: 'large', pressed: 'medium', outline: 1 },
  l: { height: 96, icon: 32, padX: 48, gap: 12, square: 'extra-large', pressed: 'large', outline: 2 },
  xl: { height: 136, icon: 40, padX: 64, gap: 16, square: 'extra-large', pressed: 'large', outline: 3 },
};

export const STATE_LAYER = { hover: 0.08, focus: 0.1, pressed: 0.1, dragged: 0.16, disabled: 0.38 } as const;
export const ELEVATION_DP = [0, 1, 3, 6, 8, 12] as const;
