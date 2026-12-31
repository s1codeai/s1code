import { Scrollbar, type ScrollbarTheme } from "nsh/base";

const thumbClass = "rounded-full bg-scrollbar hover:bg-scrollbar-hover active:bg-scrollbar-hover";

export const scrollbarTheme = {
  mode: "scrolling",
  motion: { idle: 1200, enter: 120, exit: 280 },
  vertical: { class: "absolute inset-y-0 right-0 w-2.5 py-1 pl-[3px] pr-0.5", thumbClass },
  horizontal: { class: "absolute inset-x-0 bottom-0 h-2.5 px-1 pt-[3px] pb-0.5", thumbClass },
} as const satisfies ScrollbarTheme;

export const themeBuiltInScrollbars = () => Scrollbar.setTheme(scrollbarTheme);

export const pinnedScrollbar = { ...scrollbarTheme, mode: "always" } as const satisfies ScrollbarTheme;
