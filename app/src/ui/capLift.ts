export type LaidLine = { text: string; bounds: { size: { height: number } }; ascender: number; descender: number; capHeight: number; xHeight: number };

export function capDrop(line: LaidLine, label = false) {
  if (line.capHeight <= 0) return 0;
  const middle = line.bounds.size.height / 2;
  const baseline = Math.round(middle + (line.ascender - line.descender) / 2);
  if (!label) return baseline - middle - line.capHeight / 2;
  const lower = line.text.match(/\p{Ll}/gu)?.length ?? 0;
  const mostlyLowercase = lower > line.text.length / 2 && line.xHeight > 0;
  const height = mostlyLowercase ? (line.capHeight + line.xHeight) / 2 : line.capHeight;
  return Math.max(0, baseline - middle - height / 2);
}

export function capLift(drop: number, pixelRatio: number): [number, number] | undefined {
  const lift = Math.round(drop * pixelRatio) / pixelRatio;
  return lift === 0 ? undefined : [0, -lift];
}
