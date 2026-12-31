import { computed, signal, untracked } from "nsh";

type Shown = { file: string; src: string; before?: string };

export function steadyImage(file: () => string, src: () => string | null | undefined) {
  const loaded = signal<string | null>(null);
  const shown = computed<Shown | null>((previous: Shown | null | undefined) => {
    const now = { file: file(), src: src() ?? "" };
    if (!now.src) return null;
    if (previous?.file !== now.file) return now;
    if (previous.src === now.src) return previous;
    return { ...now, before: untracked(loaded) === previous.src ? previous.src : previous.before ?? previous.src };
  });
  return {
    placeholder: () => loaded() === shown()?.src ? undefined : shown()?.before,
    done: () => loaded.set(shown()?.src ?? null),
  };
}
