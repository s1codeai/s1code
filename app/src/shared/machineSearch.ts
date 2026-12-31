const compact = (text: string) => text.toLowerCase().replace(/[\s._'’-]|的/g, "");

export function machineKeywords(name: string): string[] {
  const key = compact(name);
  const words = [name, key];
  if (key.includes("macbookpro")) words.push("mbp");
  if (key.includes("macbookair")) words.push("mba");
  return words;
}

export function matchesMachine(query: string, ...names: (string | undefined)[]): boolean {
  const text = query.trim().toLowerCase();
  if (!text) return true;
  const key = compact(text);
  return names.some((name) => !!name && (name.toLowerCase().includes(text)
    || (!!key && machineKeywords(name).some((word) => word.includes(key)))));
}
