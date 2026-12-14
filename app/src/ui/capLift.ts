export type LaidLine = { text: string; bounds: { size: { height: number } }; ascender: number; descender: number; capHeight: number };

export function capDrop(line: LaidLine) {
  if (line.capHeight <= 0) return 0;
  const middle = line.bounds.size.height / 2;
  const baseline = Math.round(middle + (line.ascender - line.descender) / 2);
  return baseline - middle - line.capHeight / 2;
}

export function capLift(drop: number, pixelRatio: number): [number, number] | undefined {
  const lift = Math.round(drop * pixelRatio) / pixelRatio;
  return lift === 0 ? undefined : [0, -lift];
}
