import { computed, keymap, type KeyBindingOptions } from "nsh";
import { watch } from "../../lib/reactive";

export const NUMBERED = 9;

export type OptionKeys = {
  count: () => number;
  pick: (index: number) => void;
  chords: () => boolean;
};

export function bindOptionKeys({ count, pick, chords }: OptionKeys) {
  const numbered = computed(() => Math.min(count(), NUMBERED));
  const bind = (prefix: string, options?: KeyBindingOptions) => (size: number) => {
    if (size === 0) return;
    const keys = Array.from({ length: size }, (_, index) => [`${prefix}${index + 1}`, () => pick(index)]);
    return keymap.bind(Object.fromEntries(keys), options);
  };
  watch(numbered, bind(""));
  watch(computed(() => (chords() ? numbered() : 0)), bind("alt+", { when: "always" }));
}
