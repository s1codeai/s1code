export type HitSlop = { top: number; right: number; bottom: number; left: number };

export function rowHitSlop(inset: number, leftGap?: number, rightGap?: number): HitSlop {
  const side = (gap: number | undefined) => (gap === undefined ? inset : Math.min(inset, gap / 2));
  return { top: inset, right: side(rightGap), bottom: inset, left: side(leftGap) };
}
