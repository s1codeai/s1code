import { cleanup, context, platform, signal, untracked, View, windowSize, type Bounds, type JSX, type Point, type Signal, type ViewRef } from "nsh";
import {
  Button as BaseButton,
  ContextMenu as BaseContextMenu,
  Menu as BaseMenu,
  MenuItem as BaseMenuItem,
  MenuSeparator as BaseMenuSeparator,
  Submenu as BaseSubmenu,
} from "nsh/base";
import { failureSlot, pressing, type FailureSlot } from "./failure";
import { Icon } from "./Icon";
import type { IconName, MicroIconName } from "./icons";
import { hoverWidth, isNarrow, popupMargin } from "./layout";
import { boxRadius, boxSize, CapsuleControls, classes, controlRadius, focusRing, floating, InPopover, type IconFit } from "./styles";
import { iconSlot } from "./IconGroup";
import { popupFade, popupStart } from "./motion";
import { Tip } from "./Tip";
import { LineMark, Txt } from "./Txt";
import { noteInput } from "../lib/input";
import { watch } from "../lib/reactive";

export type MenuWidth = "default" | "wide" | "narrow" | "details" | "compact" | "action" | "scope";

const menuWidths: Record<MenuWidth, number> = { default: 286, wide: 330, narrow: 220, details: 272, compact: 150, action: 300, scope: 417 };
const popupInset = 6;
const submenuOffset = 4;
const ruleMargin = 5;

type Span = { x: number; width: number };
type Rule = { view?: ViewRef; shown: Signal<boolean> };

type Level = {
  sheet: () => boolean;
  drilled: Signal<boolean>;
  inPlace: Signal<number | null>;
  span: Signal<Span | null>;
  icons: Signal<number>;
  rules: Rules;
};

type Rules = {
  box: (view: ViewRef) => void;
  add: (rule: Rule) => void;
  arrange: () => void;
};

function rulesOf(): Rules {
  let box: ViewRef | undefined;
  let queued = false;
  const all = new Set<Rule>();
  const place = async () => {
    queued = false;
    const list = [...all];
    const shown = list.map((rule) => untracked(rule.shown));
    const [frame, ...spots] = await Promise.all([box?.measure() ?? null, ...list.map((rule) => rule.view?.measure() ?? null)]);
    if (!frame) return;
    const placed = list
      .flatMap((rule, index) => {
        const spot = spots[index];
        return spot ? [{ rule, shown: shown[index] === true, top: spot.pagePosition.y - frame.pagePosition.y, height: spot.bounds.size.height }] : [];
      })
      .sort((a, b) => a.top - b.top);
    let end = 0;
    const gaps = placed.map((entry) => {
      const margin = entry.shown ? ruleMargin : 0;
      const gap = entry.top - margin - end;
      end = entry.top + entry.height + margin;
      return gap;
    });
    gaps.push(frame.bounds.size.height - end);
    const content = (gap: number | undefined) => gap !== undefined && gap > 0.5;
    placed.forEach((entry, index) => entry.rule.shown.set(content(gaps[index]) && gaps.slice(index + 1).some(content)));
  };
  const arrange = () => {
    if (queued) return;
    queued = true;
    void Promise.resolve().then(place);
  };
  return {
    box: (view) => {
      box = view;
      arrange();
    },
    add: (rule) => {
      all.add(rule);
      arrange();
      cleanup(() => {
        all.delete(rule);
        arrange();
      });
    },
    arrange,
  };
}

function levelOf(sheet: () => boolean): Level {
  return { sheet, drilled: signal(false), inPlace: signal<number | null>(null), span: signal<Span | null>(null), icons: signal(0), rules: rulesOf() };
}

const LevelContext = context<Level>(levelOf(() => false));

function covered(level: Level): () => boolean {
  return () => (level.sheet() && level.drilled()) || level.inPlace() !== null;
}

function measureSpan(level: Level, view: ViewRef) {
  void view.measure().then((spot) => {
    if (spot) level.span.set({ x: spot.pagePosition.x - popupInset, width: spot.bounds.size.width + 2 * popupInset });
  });
}

function placeLevel(level: Level, bounds: Bounds) {
  level.span.set({ x: bounds.origin.x, width: bounds.size.width });
}

function LevelBox(props: { level: Level; width?: MenuWidth; span?: number; measure?: boolean; children: JSX.Element }) {
  let box: ViewRef | undefined;
  return (
    <View
      ref={(view: ViewRef) => {
        box = view;
        props.level.rules.box(view);
      }}
      style={props.width && !props.level.sheet() ? { width: props.span ? props.span - 2 * popupInset : menuWidths[props.width] } : undefined}
      onLayout={() => {
        props.level.rules.arrange();
        if (props.measure && box) measureSpan(props.level, box);
      }}
    >
      {props.children}
    </View>
  );
}

const sheets = signal(0);
export const menuSheetShown = () => sheets() > 0;

function trackSheet(shown: () => boolean) {
  watch(shown, (on) => {
    if (!on) return;
    sheets.update((count) => count + 1);
    return () => sheets.update((count) => count - 1);
  });
}

type MenuFailure = { failure: () => FailureSlot | null; claim: () => FailureSlot | null };

const TriggerContext = context<{ label?: string; open: () => boolean } & MenuFailure>({ open: () => false, failure: () => null, claim: () => null });

function menuFailure(given: () => FailureSlot | undefined): MenuFailure {
  let own: FailureSlot | null = null;
  return {
    failure: () => given() ?? own,
    claim: () => (given() ? null : (own ??= failureSlot())),
  };
}

export type MenuProps = {
  trigger: JSX.Element;
  label: string;
  align?: "start" | "end";
  placement?: "top" | "bottom";
  width?: MenuWidth;
  span?: number;
  failure?: FailureSlot;
  onOpenChange?: (open: boolean) => void;
  children: JSX.Element;
};

const popupLook = `rounded-(--radius-card) ${floating} p-1 shadow-lg ${popupFade}`;
const sheetLook = "max-h-[80%] rounded-t-(--radius-dock) border-t border-line-1 bg-raised px-2 pb-4 shadow-xl";

export function Menu(props: MenuProps) {
  const open = signal(false);
  const nestedPanel = platform.os === "macos" && InPopover();
  const sheet = () => isNarrow() && !nestedPanel;
  const span = () => nestedPanel && isNarrow()
    ? hoverWidth(props.span ?? menuWidths[props.width ?? "default"] + 2 * popupInset)
    : props.span;
  const level = levelOf(sheet);
  trackSheet(() => open() && sheet());
  return (
    <TriggerContext.Provider value={{ label: props.label, open, ...menuFailure(() => props.failure) }}>
      <BaseMenu
        presentation={sheet() ? "sheet" : "popover"}
        onOpenChange={(event) => {
          open.set(event.open);
          if (!event.open) {
            level.drilled.set(false);
            level.inPlace.set(null);
          }
          props.onOpenChange?.(event.open);
        }}
        onPosition={(event) => placeLevel(level, event.bounds)}
        offset={6}
        margin={popupMargin()}
        align={props.align ?? "start"}
        placement={props.placement ?? "bottom"}
        trigger={props.trigger}
        popupClass={sheet() ? sheetLook : popupLook}
        popupStartingClass={sheet() ? undefined : popupStart()}
        backdropClass="bg-scrim"
        grabber
        grabberClass="mx-auto mt-2 mb-1 h-1 w-[34px] rounded-full bg-line-2"
      >
        <LevelContext.Provider value={level}>
          <LevelBox level={level} width={props.width ?? "default"} span={span()}>{props.children}</LevelBox>
        </LevelContext.Provider>
      </BaseMenu>
    </TriggerContext.Provider>
  );
}

export type ContextMenuProps = {
  trigger?: JSX.Element;
  anchorPoint?: Point | null;
  open?: boolean;
  failure?: FailureSlot;
  children: JSX.Element;
  onOpenChange?: (open: boolean) => void;
};

export function ContextMenu(props: ContextMenuProps) {
  const open = signal(false);
  const level = levelOf(() => false);
  return (
    <TriggerContext.Provider value={{ open: () => props.open ?? open(), ...menuFailure(() => props.failure) }}>
      <BaseContextMenu
        open={props.open}
        class={props.anchorPoint !== undefined ? "absolute left-0 top-0" : undefined}
        offset={2}
        margin={popupMargin()}
        trigger={props.trigger ?? <View class="absolute size-0 pointer-events-none" style={{ left: props.anchorPoint?.x, top: props.anchorPoint?.y }} />}
        onOpenChange={(event) => {
          open.set(event.open);
          if (!event.open) level.inPlace.set(null);
          props.onOpenChange?.(event.open);
        }}
        onPosition={(event) => placeLevel(level, event.bounds)}
        presentation="popover"
        popupClass={popupLook}
        popupStartingClass={popupStart()}
      >
        <LevelContext.Provider value={level}>
          <LevelBox level={level} width="narrow">{props.children}</LevelBox>
        </LevelContext.Provider>
      </BaseContextMenu>
    </TriggerContext.Provider>
  );
}

export const menuTriggerOpen = () => TriggerContext().open();

type MenuTriggerVariant = "picker" | "control" | "inline" | "toolbar" | "context";

export type MenuTriggerProps = {
  label?: string;
  tooltip?: JSX.Element;
  variant: MenuTriggerVariant;
  icon?: IconName;
  leading?: JSX.Element;
  trailing?: JSX.Element;
  detail?: string;
  detailTone?: "3" | "warning";
  detailTestID?: string;
  detailIcon?: { name: IconName; label: string; testID?: string };
  hideChevron?: boolean;
  testID?: string;
  truncate?: boolean;
  compactLabel?: string;
  iconTone?: "2" | "success" | "merged";
  ref?: (view: ViewRef) => void;
};

const triggerLooks: Record<MenuTriggerVariant, { frame: string; height: 24 | 28; clipped: boolean; quiet: boolean; chevron: boolean }> = {
  picker: {
    frame: "h-6 max-w-[240px] shrink gap-1 pl-2 pr-1.5 hover:bg-surface-2 aria-expanded:bg-surface-3",
    height: 24,
    clipped: true,
    quiet: false,
    chevron: true,
  },
  control: { frame: "h-7 gap-1.5 px-2.5 hover:bg-surface-2 aria-expanded:bg-surface-2", height: 28, clipped: false, quiet: true, chevron: true },
  toolbar: {
    frame: "h-6 min-w-0 shrink gap-1 px-1.5 hover:bg-surface-2 aria-expanded:bg-surface-3",
    height: 24,
    clipped: true,
    quiet: true,
    chevron: true,
  },
  inline: {
    frame: "-mx-1.5 h-6 min-w-0 shrink gap-1 px-1.5 hover:bg-surface-2 aria-expanded:bg-surface-3",
    height: 24,
    clipped: true,
    quiet: true,
    chevron: true,
  },
  context: {
    frame: "h-6 min-w-0 shrink gap-1.5 px-1.5 hover:bg-surface-2 aria-expanded:bg-surface-3",
    height: 24,
    clipped: true,
    quiet: true,
    chevron: false,
  },
};

export const contextTriggerFrame = (capsule: boolean) => `h-6 min-w-0 shrink flex-row items-center gap-1.5 px-1.5 ${controlRadius(24, capsule)} ${focusRing}`;

export function MenuTrigger(props: MenuTriggerProps) {
  const look = () => triggerLooks[props.variant];
  const clipped = () => look().clipped || props.truncate === true;
  const warning = () => props.detailTone === "warning";
  const picker = () => props.variant === "picker";
  const capsule = CapsuleControls();
  const refused = TriggerContext().claim();
  const reason = () => refused?.text();
  return (
    <View
      ref={props.ref}
      testID={props.testID}
      accessibilityLabel={picker() ? [props.label, props.detail, props.detailIcon?.label].filter(Boolean).join(", ") : undefined}
      accessibilityDescription={reason()}
      tooltip={reason() ? <Tip label={reason() ?? ""} placement="top" /> : props.tooltip}
      class={`group cursor-pointer flex-row items-center ${look().frame} ${controlRadius(look().height, capsule)} ${focusRing}`}
      classList={{ "min-w-0 max-w-full shrink": props.truncate === true }}
    >
      <If when={reason()} else={
        <If when={props.icon}>{(name) => <Icon name={name()} size={14} tone={props.iconTone ?? "3"} hoverTone="1" />}</If>
      }>
        <Icon name="alert-circle" size={14} tone="destructive" />
      </If>
      {props.leading}
      <If when={props.label}>
        <View class="min-w-0 shrink" classList={{ "hidden @[450px]:flex": props.compactLabel !== undefined }}>
          <Txt size={look().quiet ? "small" : "ui"} tone={look().quiet ? "3" : "2"}
            weight={picker() && props.detail ? "medium" : "normal"} lines={clipped() ? 1 : undefined}
            shrink={clipped()} hoverTone={look().clipped ? undefined : "1"}>
            {props.label}
          </Txt>
        </View>
      </If>
      <If when={props.compactLabel}>
        {(label) => <View class="shrink-0 @[450px]:hidden"><Txt size="small" tone="2">{label()}</Txt></View>}
      </If>
      {props.trailing}
      <If when={props.detail}>
        {(detail) => (
          <View class="min-w-0 flex-row items-center" classList={{ "ml-1 max-w-[96px] shrink": picker() }}>
            <Txt size={warning() ? "small" : "ui"} tone={props.detailTone ?? "3"} lines={1} shrink testID={props.detailTestID}>
              {detail()}
            </Txt>
          </View>
        )}
      </If>
      <If when={props.detailIcon}>{(icon) => <View class="shrink-0" testID={icon().testID}><Icon name={icon().name} size={14} tone="3" /></View>}</If>
      <If when={look().chevron && !props.hideChevron}><Icon name="chevron-down" size={12} tone={look().clipped ? "3" : "4"} /></If>
    </View>
  );
}

type MenuIconTriggerVariant = "plain" | "row" | "round";

type MenuIconGlyph = ({ icon: IconName } & IconFit) | { icon: MicroIconName; iconSize: 12; size: 20 | 24 | 26 };

export type MenuIconTriggerProps = MenuIconGlyph & {
  variant?: MenuIconTriggerVariant;
  active?: boolean;
  tone?: "warning";
  label?: string;
  description?: string;
  tooltip?: JSX.Element;
  hitSlop?: number;
  testID?: string;
};

const iconTriggerLooks: Record<MenuIconTriggerVariant, string> = {
  plain: "hover:bg-surface-2 aria-expanded:bg-surface-3",
  row: "hover:bg-surface-3 aria-expanded:bg-surface-3",
  round: "rounded-full hover:bg-surface-2 aria-expanded:bg-surface-3",
};

export function MenuIconTrigger(props: MenuIconTriggerProps) {
  const variant = () => props.variant ?? "plain";
  const menu = TriggerContext();
  const label = () => props.label ?? menu.label;
  const slot = iconSlot();
  const refused = menu.claim();
  const reason = () => refused?.text();
  const tone = () => props.tone ?? (props.active === true ? "1" : "3");
  const hoverTone = () => props.tone ? undefined : "1";
  const tip = () => {
    const text = reason() ?? label();
    if (menu.open()) return undefined;
    return (reason() ? undefined : props.tooltip) ?? (text ? <Tip label={text} /> : undefined);
  };
  return (
    <View
      testID={props.testID}
      accessibilityLabel={label()}
      tooltip={tip()}
      accessibilityDescription={reason() ?? props.description}
      hitSlop={slot.hitSlop(props.hitSlop ?? 0)}
      class={classes("group cursor-pointer shrink-0 items-center justify-center", boxSize[props.size ?? slot.size ?? 28], variant() === "round" ? "" : boxRadius[props.size ?? slot.size ?? 28], iconTriggerLooks[variant()], focusRing)}
      classList={{ "bg-surface-2": variant() === "plain" && props.active === true }}
    >
      <If when={reason()} else={
        <If when={props.iconSize === 12 ? props.icon : undefined} else={
          <Icon name={props.icon} size={props.iconSize === 14 ? 14 : 16} tone={tone()} hoverTone={hoverTone()} />
        }>
          {(micro) => <Icon name={micro()} size={12} tone={tone()} hoverTone={hoverTone()} />}
        </If>
      }>
        <Icon name="alert-circle" size={14} tone="destructive" />
      </If>
    </View>
  );
}

export type MenuItemProps = {
  label: string;
  icon?: IconName;
  leading?: JSX.Element;
  trailing?: JSX.Element;
  destructive?: boolean;
  closeOnSelect?: boolean;
  description?: string;
  hint?: string;
  checked?: boolean;
  checkable?: boolean | "multiple";
  checkSlot?: boolean;
  disabled?: boolean;
  testID?: string;
  onSelect?: () => void;
  compact?: boolean;
};

function useIconSlot(marked: () => boolean): () => boolean {
  const level = LevelContext();
  watch(marked, (on) => {
    if (!on) return;
    level.icons.update((count) => count + 1);
    return () => level.icons.update((count) => count - 1);
  });
  return () => !marked() && level.icons() > 0;
}

function Lead(props: MenuItemProps) {
  const reserved = useIconSlot(() => props.icon !== undefined || props.leading !== undefined);
  return (
    <If when={props.leading === undefined} else={<LineMark wide>{props.leading}</LineMark>}>
      <If when={props.icon} else={<If when={reserved()}><View class="w-4 shrink-0" /></If>}>
        {(name) => (
          <LineMark><Icon name={name()} tone={props.destructive ? "destructive" : "2"} /></LineMark>
        )}
      </If>
    </If>
  );
}

function ItemBody(props: MenuItemProps) {
  return (
    <>
      <View class="flex-1 gap-0.5" tooltip={props.hint ? <Tip label={props.hint} placement="left" /> : undefined}>
        <Txt tone={props.destructive ? "destructive" : "1"}>{props.label}</Txt>
        <If when={props.description}>{(text) => <Txt size="small" tone="3">{text()}</Txt>}</If>
      </View>
      <If when={props.trailing}>
        <View class="shrink-0 flex-row items-center gap-1.5 self-center">{props.trailing}</View>
      </If>
      <If when={props.checkable === true || props.checkSlot === true}>
        <View class="w-3 shrink-0 items-center justify-center self-center">
          <If when={props.checked === true}>
            <Icon name="check" size={12} tone="1" />
          </If>
        </View>
      </If>
    </>
  );
}

const rowLook = "group cursor-pointer disabled:cursor-default flex-row gap-2 rounded-(--radius-row) px-[9px] disabled:opacity-40";

const popupRow: Record<"start" | "center", string> = {
  start: "items-start py-1.5 hover:bg-surface-2 focus:bg-surface-2 active:bg-surface-3",
  center: "items-center py-1.5 hover:bg-surface-2 focus:bg-surface-2 active:bg-surface-3",
};
const sheetRow = `min-h-11 items-center py-2 active:bg-surface-2 ${focusRing}`;

function rowStates(sheet: () => boolean, hidden: () => boolean, align: "start" | "center", compact?: "single" | "described") {
  return {
    [popupRow[align]]: !sheet() && !compact,
    "min-h-7 items-center py-1 hover:bg-surface-2 focus:bg-surface-2 active:bg-surface-3": !sheet() && compact === "single",
    "min-h-11 items-center py-[3px] hover:bg-surface-2 focus:bg-surface-2 active:bg-surface-3": !sheet() && compact === "described",
    [sheetRow]: sheet(),
    hidden: hidden(),
  };
}

export function MenuItem(props: MenuItemProps) {
  const level = LevelContext();
  const menu = TriggerContext();
  const hidden = covered(level);
  const compact = () => {
    if (!props.compact) return undefined;
    return props.description ? "described" : "single";
  };
  const role = () => {
    if (props.checkable === "multiple") return "menuitemcheckbox";
    return props.checkable ? "menuitemradio" : "menuitem";
  };
  return (
    <BaseMenuItem
      testID={props.testID}
      checked={props.checkable ? props.checked === true : undefined}
      role={role()}
      disabled={props.disabled === true || level.inPlace() !== null}
      closeOnSelect={props.closeOnSelect}
      onSelect={() => {
        noteInput();
        const slot = menu.failure();
        if (slot) pressing(slot, () => props.onSelect?.());
        else props.onSelect?.();
      }}
      accessibilityLabel={props.label}
      accessibilityDescription={props.description}
      indicatorClass="hidden"
      class={rowLook}
      classList={rowStates(level.sheet, hidden, "start", compact())}
    >
      <Lead {...props} />
      <ItemBody {...props} />
    </BaseMenuItem>
  );
}

export function MenuSeparator(props: { testID?: string }) {
  const level = LevelContext();
  const hidden = covered(level);
  const rule: Rule = { shown: signal(true) };
  level.rules.add(rule);
  return (
    <BaseMenuSeparator
      testID={props.testID}
      ref={(view: ViewRef) => {
        rule.view = view;
        level.rules.arrange();
      }}
      onLayout={level.rules.arrange}
      class="mx-[9px] bg-line-1"
      classList={{ "my-[5px] h-px": rule.shown(), "my-0 h-0": !rule.shown(), hidden: hidden() }}
    />
  );
}

export function MenuNote(props: { text: string; tone?: "3" | "warning"; leading?: JSX.Element; detail?: string; testID?: string }) {
  const hidden = covered(LevelContext());
  return (
    <View testID={props.testID} class="flex-row items-center gap-1.5 px-[9px] pt-1.5 pb-1" classList={{ hidden: hidden() }}>
      <If when={props.leading}>{props.leading}</If>
      <Txt size="small" tone={props.tone ?? "3"} shrink lines={props.tone === "warning" ? undefined : 1}>
        {props.text}
      </Txt>
      <If when={props.detail}>{(detail) => <Txt size="small" tone="warning" shrink lines={1}>{detail()}</Txt>}</If>
    </View>
  );
}

export type SubMenuProps = {
  label: string;
  icon?: IconName;
  value?: string;
  width?: MenuWidth;
  compact?: boolean;
  dot?: boolean;
  testID?: string;
  children: JSX.Element;
};

function SubRow(props: SubMenuProps) {
  const reserved = useIconSlot(() => props.icon !== undefined);
  return (
    <>
      <If when={props.icon} else={<If when={reserved()}><View class="w-4 shrink-0" /></If>}>
        {(name) => <Icon name={name()} tone="2" />}
      </If>
      <Txt lines={1} shrink>
        {props.label}
      </Txt>
      <View class="min-w-0 flex-1 flex-row justify-end">
        <If when={props.value}>
          {(value) => (
            <Txt tone="3" lines={1} shrink>
              {value()}
            </Txt>
          )}
        </If>
      </View>
      <If when={props.dot}>
        <View class="size-[5px] shrink-0 rounded-full bg-fg-3" />
      </If>
      <Icon name="chevron-right" size={12} tone="3" />
    </>
  );
}

function SubTrigger(props: SubMenuProps) {
  const sheet = LevelContext().sheet;
  return (
    <View
      testID={props.testID}
      class="group cursor-pointer flex-row items-center gap-2 rounded-(--radius-row) px-[9px]"
      classList={{
        "hover:bg-surface-2 focus:bg-surface-2 aria-expanded:bg-surface-2": !sheet(),
        "py-1.5": !sheet() && !props.compact,
        "min-h-7 py-1": !sheet() && props.compact === true,
        "min-h-11 py-2 active:bg-surface-2": sheet(),
      }}
    >
      <SubRow {...props} />
    </View>
  );
}

function SubBack(props: { label: string; sheet: boolean }) {
  return (
    <View
      class="flex-row items-center gap-2"
      classList={{ "min-h-11 rounded-(--radius-row) px-[9px] py-2 active:bg-surface-2": props.sheet }}
    >
      <View class="w-4 shrink-0 items-center">
        <Icon name="chevron-left" size={12} tone="3" />
      </View>
      <Txt tone={props.sheet ? "3" : "1"} grow lines={1}>
        {props.label}
      </Txt>
    </View>
  );
}

let nextSubMenu = 0;

function fitsBeside(level: Level, width: MenuWidth): boolean {
  const span = level.span();
  if (!span) return true;
  const need = menuWidths[width] + 2 * popupInset + submenuOffset;
  const margin = popupMargin();
  return windowSize().width - margin - (span.x + span.width) >= need || span.x - margin >= need;
}

function InPlaceSubMenu(props: SubMenuProps & { id: number }) {
  const level = LevelContext();
  const inner = { ...levelOf(() => false), span: level.span };
  const hidden = covered(level);
  const open = () => level.inPlace() === props.id;
  cleanup(() => {
    if (untracked(open)) level.inPlace.set(null);
  });
  return (
    <>
      <BaseMenuItem
        testID={props.testID}
        role="menuitem"
        accessibilityLabel={props.label}
        accessibilityState={{ expanded: open(), hasPopup: true }}
        disabled={level.inPlace() !== null}
        closeOnSelect={false}
        onSelect={() => level.inPlace.set(props.id)}
        indicatorClass="hidden"
        class={rowLook}
        classList={rowStates(level.sheet, hidden, "center", props.compact ? "single" : undefined)}
      >
        <SubRow {...props} />
      </BaseMenuItem>
      <If when={open()}>
        <LevelContext.Provider value={inner}>
          <LevelBox level={inner}>
            <BaseMenuItem
              testID={props.testID ? `${props.testID}-back` : undefined}
              role="menuitem"
              accessibilityLabel={props.label}
              disabled={inner.inPlace() !== null}
              closeOnSelect={false}
              onSelect={() => level.inPlace.set(null)}
              indicatorClass="hidden"
              class={rowLook}
              classList={rowStates(level.sheet, covered(inner), "center")}
            >
              <SubBack label={props.label} sheet={false} />
            </BaseMenuItem>
            <MenuSeparator />
            {props.children}
          </LevelBox>
        </LevelContext.Provider>
      </If>
    </>
  );
}

function CascadeSubMenu(props: SubMenuProps) {
  const level = LevelContext();
  const inner = levelOf(level.sheet);
  return (
    <BaseSubmenu
      offset={submenuOffset}
      trigger={<SubTrigger {...props} />}
      back={<SubBack label={props.label} sheet />}
      onOpenChange={(event) => {
        level.drilled.set(event.open);
        if (!event.open) {
          inner.drilled.set(false);
          inner.inPlace.set(null);
        }
      }}
    >
      <LevelContext.Provider value={inner}>
        <LevelBox level={inner} width={level.sheet() ? undefined : props.width ?? "narrow"} measure={!level.sheet()}>{props.children}</LevelBox>
      </LevelContext.Provider>
    </BaseSubmenu>
  );
}

export function SubMenu(props: SubMenuProps) {
  const level = LevelContext();
  const id = ++nextSubMenu;
  const inPlace = () => !level.sheet() && !fitsBeside(level, props.width ?? "narrow");
  return (
    <If when={inPlace()} else={<CascadeSubMenu {...props} />}>
      <InPlaceSubMenu {...props} id={id} />
    </If>
  );
}

export function MenuHeader(props: { label: string; action?: string; testID?: string; onAction?: () => void }) {
  const hidden = covered(LevelContext());
  return (
    <View class="h-7 flex-row items-center pl-[9px] pr-1" classList={{ hidden: hidden() }}>
      <Txt size="small" tone="3" grow>
        {props.label}
      </Txt>
      <If when={props.action}>
        {(action) => (
          <BaseButton
            testID={props.testID}
            accessibilityLabel={action()}
            onPress={() => props.onAction?.()}
            class="group cursor-pointer h-6 items-center justify-center rounded-(--radius-compact) px-1.5 hover:bg-surface-2"
          >
            <Txt size="small" tone="3" hoverTone="1">
              {action()}
            </Txt>
          </BaseButton>
        )}
      </If>
    </View>
  );
}
