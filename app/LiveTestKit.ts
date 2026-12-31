export const wide = { width: 1200, height: 800 };

export function missingKeys(texts: string[]): string[] {
  return texts.filter((text) => text.startsWith("en.") || text.startsWith("zh-CN."));
}
