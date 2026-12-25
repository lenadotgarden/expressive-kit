import {
  type MaterialShapeName,
  Morph,
  materialShape,
  materialShapeNames,
  morphToPath,
  polygonToPath,
  toSvgPathData,
} from '@kyralabs/m3e-shapes';

export type { MaterialShapeName };
export { materialShapeNames };

/** Where a shape name is used as a semantic mapping (categories, badges ...). */
export const SHAPE_NAMES: readonly MaterialShapeName[] = materialShapeNames;

const morphs = new Map<string, Morph>();

/** Morph objects are expensive to build (feature matching): cache one per pair. */
export function getMorph(from: MaterialShapeName, to: MaterialShapeName): Morph {
  const key = `${from}>${to}`;
  let m = morphs.get(key);
  if (!m) {
    m = new Morph(materialShape(from), materialShape(to));
    morphs.set(key, m);
  }
  return m;
}

/**
 * SVG path `d` (viewBox 0 0 1 1) of the morph at `progress`. 0 = `from`, 1 = `to`.
 * Progress outside 0..1 is allowed: spring overshoot over-rotates the interpolation a little, which is the point.
 */
export function shapePath(
  from: MaterialShapeName,
  to: MaterialShapeName,
  progress: number,
  digits = 4,
): string {
  if (from === to) return shapeStatic(from, digits);
  return toSvgPathData(morphToPath(getMorph(from, to), progress), digits);
}

const statics = new Map<string, string>();
export function shapeStatic(name: MaterialShapeName, digits = 4): string {
  const key = `${name}:${digits}`;
  let d = statics.get(key);
  if (!d) {
    d = toSvgPathData(polygonToPath(materialShape(name)), digits);
    statics.set(key, d);
  }
  return d;
}

/** Number of cubic segments in a path (the morph keeps this constant across progress). */
export function cubicCount(d: string): number {
  return (d.match(/C/g) ?? []).length;
}
