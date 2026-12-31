import { context, signal, type JSX } from "nsh";
import { watch } from "../lib/reactive";

export const AroundMenu = context<(() => boolean) | null>(null);
const InsideMenu = context<((step: 1 | -1) => void) | null>(null);

export function keepRowLit(open: () => boolean) {
  const count = InsideMenu();
  if (!count) return;
  watch(open, (on) => {
    if (!on) return;
    count(1);
    return () => count(-1);
  });
}

export type Hold = { held: () => boolean; pinned: () => boolean; count: (step: 1 | -1) => void };

export function rowHold(): Hold {
  const around = AroundMenu();
  const inside = signal(0);
  return {
    held: () => around?.() === true || inside() > 0,
    pinned: () => inside() > 0,
    count: (step) => inside.update((value) => value + step),
  };
}

export const heldFill = (look: string) =>
  look.split(" ").filter((name) => name.startsWith("hover:bg-")).map((name) => name.slice("hover:".length)).join(" ");

export function RowHold(props: { hold?: Hold; children: JSX.Element }) {
  return (
    <AroundMenu.Provider value={null}>
      <InsideMenu.Provider value={props.hold?.count ?? null}>{props.children}</InsideMenu.Provider>
    </AroundMenu.Provider>
  );
}
