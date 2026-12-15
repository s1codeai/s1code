import { computed, Scroll, signal, untracked, View, type JSX, type ScrollRef, type WheelEvent } from "nsh";
import { t } from "nsh/i18n";
import { clamp } from "../../lib/collections";
import { watch } from "../../lib/reactive";
import { pending } from "../../lib/timers";
import type { AgentView } from "../../store/types";
import { AgentLogo } from "../../ui/AgentLogo";
import { Icon } from "../../ui/Icon";
import { Material, materialShade } from "../../ui/Material";
import { ease, glide, moving } from "../../ui/motion";
import { Pressable } from "../../ui/Pressable";
import { scrollEdges } from "../../ui/scrollEdges";
import { Txt } from "../../ui/Txt";
import { favoriteIcon } from "../settings/favoriteIcon";
import { agentBrand } from "../settings/providers/runtime";
import { DockLabel, dockHover, type DockLabelItem } from "./DockLabel";
import { favoritesTab } from "./pickerState";

export type ModelDockProps = {
  catalog: AgentView[];
  prefix: string;
  focus: string | undefined;
  current: string | undefined;
  kind?: string;
  compact: boolean;
  named: boolean;
  favorites: boolean;
  lockReason?: string;
  switchingContext?: boolean;
  onOpen: (id: string) => void;
};

type Spot = { x: number; width: number };

const peek = 40;

const calm = new Map([["opencode", 0.12], ["pi", 0.2]]);

export function ModelDock(props: ModelDockProps) {
  const spots = signal<Record<string, Spot>>({});
  const place = computed(() => props.focus === undefined ? undefined : spots()[props.focus]);
  const reveal = pending();
  const hover = dockHover();
  const edges = scrollEdges("horizontal", peek);
  let scroll: ScrollRef | undefined;
  const center = () => {
    const spot = spots()[hover.target() ?? ""];
    if (!spot) return undefined;
    const x = spot.x + spot.width / 2 - edges.offset();
    return x > 0 && x < edges.size() ? x : undefined;
  };
  const bring = (id: string, animated: boolean) => {
    const spot = untracked(spots)[id];
    const size = untracked(edges.size);
    if (!spot || !size) return;
    const from = untracked(edges.offset);
    const x = clamp(clamp(from, spot.x + spot.width + peek - size, spot.x - peek), 0, untracked(edges.limit));
    if (Math.abs(x - from) > 0.5) scroll?.scrollTo({ x, animated });
  };
  const wheel = ({ delta, deltaMode }: WheelEvent) => {
    scroll?.scrollTo({ x: clamp(edges.offset() + delta.y * (deltaMode === "lines" ? 40 : 1), 0, edges.limit()), animated: false });
  };
  const locked = (agent: AgentView) => agent.agentId !== props.current && !!props.lockReason;
  const note = (agent: AgentView) => {
    if (agent.available) return locked(agent) ? t("picker.locked") : undefined;
    return agent.probePending ? t("settings.provider.checking") : t("settings.provider.unavailable");
  };
  const labels = computed<DockLabelItem[]>(() => [
    { id: favoritesTab, text: props.favorites ? t("picker.favorites") : t("picker.noFavorites") },
    ...props.catalog.map((agent) => ({ id: agent.agentId, text: agentBrand(agent), note: note(agent) })),
  ]);
  let settled = false;
  const aim = computed(() => `${props.focus}/${place()?.x}/${place()?.width}/${edges.size()}`);
  watch(aim, () => {
    const id = props.focus;
    if (!id || !untracked(place) || !untracked(edges.size)) return;
    const animated = settled && untracked(moving);
    reveal.frame(() => {
      settled = true;
      bring(id, animated);
    });
  });
  const slide = glide(() => `${place()?.x}/${place()?.width}`, () => place() !== undefined);
  const tile = (id: string, label: string, name: string, art: (lit: boolean) => JSX.Element, options: { disabled: () => boolean; detail: () => string | undefined }) => {
    const on = () => props.focus === id;
    return (
      <View
        class={`h-full shrink-0 transition-transform ${ease.lively}`}
        classList={{ "min-w-8": !props.compact, "min-w-6.5": props.compact, "max-w-[52px] grow basis-0": !(on() && props.named), "px-2": on() && props.named, "hover:-translate-y-0.5": !options.disabled() && !on() }}
        onMouseEnter={() => hover.enter(id)}
        onMouseLeave={() => hover.leave(id)}
        onFocusIn={() => {
          hover.focus(id);
          bring(id, moving());
        }}
        onFocusOut={hover.blur}
        onLayout={({ bounds }) => spots.set({ ...spots(), [id]: { x: bounds.origin.x, width: bounds.size.width } })}
      >
        <Pressable
          testID={`${props.prefix}-${id === favoritesTab ? "favorites" : id}`}
          label={label}
          shape="dock"
          selected={on()}
          disabled={options.disabled()}
          description={options.detail()}
          onPress={() => {
            hover.press();
            props.onOpen(id);
          }}
        >
          <View class="relative size-[18px] shrink-0">
            <View class="absolute inset-0 transition-opacity duration-200" classList={{ "opacity-0": on() }}>{art(false)}</View>
            <View class="absolute inset-0 transition-opacity duration-200" classList={{ "opacity-0": !on() }} style={materialShade()}>{art(true)}</View>
          </View>
          <If when={props.named && on()}>
            <View style={materialShade()}><Txt tone="on-material" weight="medium" lines={1}>{name}</Txt></View>
          </If>
        </Pressable>
      </View>
    );
  };
  return (
    <View class="relative z-10 shrink-0">
      <Scroll horizontal ref={(view) => { scroll = view; }} testID={`${props.prefix}-dock`} scrollbar={false} class="shrink-0" classList={{ "h-10": !props.compact, "h-8": props.compact }}
        style={edges.style()} onLayout={edges.view} onScroll={edges.scroll}>
        <View class={`relative h-full min-w-full shrink-0 flex-row justify-center pt-0.5 ${props.compact ? "gap-0.5" : "gap-1"}`} onLayout={edges.content} panActivation={{ activeOffsetY: 1 }} onWheel={wheel}>
          <If when={place()}>
            {(spot) => (
              <View ref={slide} class="pointer-events-none absolute bottom-0 top-0.5" style={{ left: spot().x, width: spot().width }}>
                <Material class="absolute inset-0 rounded-(--radius-card)" kind={props.kind} energy={calm.get(props.kind ?? "") ?? 0.75} />
              </View>
            )}
          </If>
          {tile(favoritesTab, t("picker.favorites"), t("picker.favorites"), (lit) => <Icon name={favoriteIcon(true)} size={18} tone={lit ? "on-material" : "3"} />, {
            disabled: () => !props.favorites,
            detail: () => props.favorites ? undefined : t("picker.noFavorites"),
          })}
          <Each of={props.catalog} key={(agent) => agent.agentId}>
            {(agent) => {
              const other = () => agent().agentId !== props.current;
              return tile(agent().agentId, agent().name, agentBrand(agent()), (lit) => <AgentLogo kind={agent().kind} size={18} mono={lit ? "on-material" : undefined} pulse={agent().probePending} />, {
                disabled: () => !agent().available || locked(agent()),
                detail: () => {
                  if (agent().probePending) return t("settings.status.checking");
                  if (!agent().available) return t("picker.agentUnavailable");
                  if (!other()) return undefined;
                  return props.lockReason ?? (props.switchingContext ? t("agent.switchNote") : undefined);
                },
              });
            }}
          </Each>
        </View>
      </Scroll>
      <DockLabel items={labels()} target={hover.target()} open={hover.open()} center={center()} track={edges.size()} scrolled={edges.offset()} below={props.compact} testID={`${props.prefix}-dock-label`} />
    </View>
  );
}
