import { Scroll, signal, View, type JSX, type ScrollRef, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { latest, watch } from "../lib/reactive";
import { pending } from "../lib/timers";
import { ControlRow } from "./ControlRow";
import { IconButton } from "./IconButton";
import { scrollbarTheme } from "./scrollbar";

export function TabStrip(props: { selected: string | null; children: (ref: (id: string, view?: ViewRef) => void) => JSX.Element }) {
  const frame = pending();
  const latestMeasure = latest();
  const width = signal(0);
  const content = signal(0);
  const offset = signal(0);
  const overflows = () => content() > width() + 1;
  const tabs = new Map<string, ViewRef>();
  let scroll: ScrollRef | undefined;
  const go = (x: number) => scroll?.scrollTo({ x: Math.max(0, x), animated: false });
  const reveal = async () => {
    const current = props.selected;
    const fresh = latestMeasure();
    const [viewport, active] = await Promise.all([scroll?.measure(), current ? tabs.get(current)?.measure() : undefined]);
    if (!fresh() || !viewport || !active || current !== props.selected) return;
    const left = active.pagePosition.x - viewport.pagePosition.x;
    const right = left + active.bounds.size.width - viewport.bounds.size.width;
    if (left < 0) go(offset() + left);
    else if (right > 0) go(offset() + right);
  };
  watch(() => `${props.selected}:${width()}:${content()}`, () => frame.frame(() => void reveal()));
  return <View class="min-w-0 flex-1 flex-row items-center">
    <Scroll scrollbar={scrollbarTheme} horizontal ref={(view) => { scroll = view; }} class="min-w-0 flex-1"
      onLayout={({ bounds }) => width.set(bounds.size.width)} onScroll={({ offset: next }) => offset.set(next.x)}>
      <View class="shrink-0 flex-row items-center gap-1" onLayout={({ bounds }) => content.set(bounds.size.width)}>
        {props.children((id, view) => {
          if (view) tabs.set(id, view);
          else tabs.delete(id);
        })}
      </View>
    </Scroll>
    <If when={overflows()}>
      <ControlRow height={24}><IconButton icon="chevron-left" label={t("forge.scrollTabsLeft")} disabled={offset() < 1}
        onPress={() => go(offset() - width() * 0.75)} />
      <IconButton icon="chevron-right" label={t("forge.scrollTabsRight")} disabled={offset() + width() >= content() - 1}
        onPress={() => go(offset() + width() * 0.75)} /></ControlRow>
    </If>
  </View>;
}
