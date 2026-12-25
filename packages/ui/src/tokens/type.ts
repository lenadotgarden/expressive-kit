/** M3 type scale + Emphasized variants. Mirrors src/styles/type.css (a test keeps the two in sync). */
export type TypeRole =
  | 'display-large'
  | 'display-medium'
  | 'display-small'
  | 'headline-large'
  | 'headline-medium'
  | 'headline-small'
  | 'title-large'
  | 'title-medium'
  | 'title-small'
  | 'body-large'
  | 'body-medium'
  | 'body-small'
  | 'label-large'
  | 'label-medium'
  | 'label-small';

export interface TypeStyle {
  size: number;
  line: number;
  tracking: number;
  weight: number;
  /** Weight of the Emphasized variant. */
  emphasized: number;
}

const t = (size: number, line: number, tracking: number, weight: number, emphasized: number): TypeStyle => ({
  size,
  line,
  tracking,
  weight,
  emphasized,
});

export const TYPE_SCALE: Readonly<Record<TypeRole, TypeStyle>> = {
  'display-large': t(57, 64, -0.25, 400, 500),
  'display-medium': t(45, 52, 0, 400, 500),
  'display-small': t(36, 44, 0, 400, 500),
  'headline-large': t(32, 40, 0, 400, 500),
  'headline-medium': t(28, 36, 0, 400, 500),
  'headline-small': t(24, 32, 0, 400, 500),
  'title-large': t(22, 28, 0, 400, 500),
  'title-medium': t(16, 24, 0.15, 500, 700),
  'title-small': t(14, 20, 0.1, 500, 700),
  'body-large': t(16, 24, 0.5, 400, 500),
  'body-medium': t(14, 20, 0.25, 400, 500),
  'body-small': t(12, 16, 0.4, 400, 500),
  'label-large': t(14, 20, 0.1, 500, 700),
  'label-medium': t(12, 16, 0.5, 500, 700),
  'label-small': t(11, 16, 0.5, 500, 700),
};

/** Roboto Flex variable axes available in the shipped subset. */
export const FONT_AXES = {
  wght: { min: 100, max: 1000, default: 400 },
  wdth: { min: 50, max: 125, default: 100 },
  opsz: { min: 8, max: 48, default: 14 },
} as const;

/** Width squeeze for big numbers: keeps long counters (3+ digits) inside their box. */
export function widthForDigits(digits: number): number {
  return Math.max(70, Math.min(100, 100 - Math.max(0, digits - 2) * 8));
}
