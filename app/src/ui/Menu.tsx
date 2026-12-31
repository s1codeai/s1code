import { cleanup, context, platform, Scroll, signal, untracked, View, windowSize, type Bounds, type JSX, type Point, type Signal, type ViewRef } from "nsh";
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
import type { IconName } from "./icons";
import { hoverWidth, isNarrow, menuWidths, popupMargin } from "./layout";
import { covered, levelOf, LevelContext, menuLevel, menuRow, type Level, type MenuRow, type Rule } from "./menuLevel";
import { besideIcon, control, corner, RowControls, rowSlot, type ControlSize } from "./control";
import { CapsuleControls, classes, controlCorner, fieldFrame, focusRing, floating, InPopover, pressScale, rowHeld, sheetPress } from "./styles";
import { popupFade, popupStart, Spinner } from "./motion";
import { AroundMenu, keepRowLit } from "./RowHold";
import { scrollbarTheme } from "./scrollbar";
import { SkeletonRows } from "./Skeleton";
import { ClipText, Tip } from "./Tip";
import { LineMark, Txt } from "./Txt";
import { Widest } from "./Widest";
import { noteInput } from "../lib/input";
import { watch } from "../lib/reactive";
import { pending } from "../lib/timers";

const popupInset = 4;
const submenuOffset = 4;

type Fit = { wide?: boolean; minWidth?: number };

function placeLevel(level: Level, bounds: Bounds) {
  level.span.set({ x: bounds.origin.x, width: bounds.size.width });
}

function fitStyle(fit: Fit, held: number | null) {
  const most = hoverWidth(menuWidths.max) - 2 * popupInset;
  if (fit.wide) return { width: most };
  if (held !== null) return { width: Math.min(most, held) };
  return { minWidth: Math.min(most, Math.max(menuWidths.min, fit.minWidth ?? 0) - 2 * popupInset), maxWidth: most };
}

function LevelBox(props: { level: Level; fit?: Fit; onPlaced?: (popup: Bounds) => void; children: JSX.Element }) {
  let box: ViewRef | undefined;
  const width = signal<number | null>(null);
  const settled = pending();
  const report = () => {
    const placed = props.onPlaced;
    if (!placed) return;
    void box?.measure().then((spot) => {
      if (!spot) return;
      const { pagePosition: { x, y }, bounds: { size } } = spot;
      placed({ origin: { x: x - popupInset, y: y - popupInset }, size: { width: size.width + 2 * popupInset, height: size.height + 2 * popupInset } });
    });
  };
  return (
    <View
      ref={(view: ViewRef) => {
        box = view;
        props.level.rules.box(view);
      }}
      class="gap-0.5"
      style={props.fit && !props.level.sheet() ? fitStyle(props.fit, width()) : undefined}
      onMouseEnter={props.level.light.enter}
      onMouseLeave={props.level.light.leave}
      onLayout={({ bounds }) => {
        props.level.rules.arrange();
        report();
        if (width() === null && bounds.size.width > 0) settled.frame(() => width.set(bounds.size.width));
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

const TriggerContext = context<{ label?: string; open: () => boolean; fit: (width: number) => void } & MenuFailure>({
  open: () => false,
  fit: () => {},
  failure: () => null,
  claim: () => null,
});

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
  wide?: boolean;
  failure?: FailureSlot;
  onOpenChange?: (open: boolean) => void;
  children: JSX.Element;
};

const popupLook = `${corner.card} ${floating} p-[3px] shadow-lg ${popupFade}`;
const sheetLook = `max-h-[80%] ${corner.sheet} border-t border-line-1 bg-raised px-2 pb-4 shadow-xl`;

export function Menu(props: MenuProps) {
  const open = signal(false);
  const nestedPanel = platform.os === "macos" && InPopover();
  const sheet = () => isNarrow() && !nestedPanel;
  const level = levelOf(sheet);
  const trigger = signal(0);
  trackSheet(() => open() && sheet());
  keepRowLit(open);
  return (
    <TriggerContext.Provider value={{ label: props.label, open, fit: trigger.set, ...menuFailure(() => props.failure) }}>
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
          <RowControls.Provider value={undefined}>
            <LevelBox level={level} fit={{ wide: props.wide, minWidth: trigger() }}>{props.children}</LevelBox>
          </RowControls.Provider>
        </LevelContext.Provider>
      </BaseMenu>
    </TriggerContext.Provider>
  );
}

export type ContextMenuProps = {
  trigger?: JSX.Element;
  anchorPoint?: Point | null;
  open?: boolean;
  area?: boolean;
  class?: string;
  disabled?: boolean;
  failure?: FailureSlot;
  children: JSX.Element;
  onOpenChange?: (open: boolean) => void;
};

export function ContextMenu(props: ContextMenuProps) {
  const open = signal(false);
  const shown = () => props.open ?? open();
  const level = levelOf(() => false);
  return (
    <TriggerContext.Provider value={{ open: shown, fit: () => {}, ...menuFailure(() => props.failure) }}>
      <AroundMenu.Provider value={props.area ? null : shown}>
        <BaseContextMenu
          open={props.open}
          disabled={props.disabled}
          class={props.anchorPoint !== undefined ? "absolute left-0 top-0" : props.class}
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
            <RowControls.Provider value={undefined}>
              <LevelBox level={level} fit={{}}>{props.children}</LevelBox>
            </RowControls.Provider>
          </LevelContext.Provider>
        </BaseContextMenu>
      </AroundMenu.Provider>
    </TriggerContext.Provider>
  );
}

export function menuAtPoint() {
  const open = signal(false);
  const point = signal<Point | null>(null);
  return {
    open: () => open(),
    show(at: Point) {
      if (open()) return;
      point.set(at);
      open.set(true);
    },
    menu: (items: () => JSX.Element) => (
      <ContextMenu area open={open()} anchorPoint={point()} onOpenChange={open.set}>{items()}</ContextMenu>
    ),
  };
}

export function OwnItems<T>(props: { of: T; items: (of: T) => JSX.Element }) {
  return untracked(() => props.items(props.of));
}

export const claimMenuFailure = () => TriggerContext().claim();
export const fitMenuToTrigger = () => TriggerContext().fit;

type MenuTriggerVariant = "picker" | "field" | "control" | "inline" | "toolbar" | "context" | "add";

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
  busy?: boolean;
  testID?: string;
  truncate?: boolean;
  bare?: boolean;
  compactLabel?: string;
  labels?: readonly string[];
  cut?: boolean;
  iconTone?: "2" | "success" | "merged";
  ref?: (view: ViewRef) => void;
};

const triggerLooks: Record<MenuTriggerVariant, { frame: string; height?: 24; clipped: boolean; quiet: boolean; chevron: boolean }> = {
  picker: {
    frame: "max-w-60 shrink pl-2 pr-1.5 hover:bg-surface-2 aria-expanded:bg-surface-2",
    clipped: true,
    quiet: false,
    chevron: true,
  },
  field: {
    frame: `max-w-60 shrink border-line-2 pl-[9px] pr-[7px] hover:bg-surface-2 aria-expanded:bg-surface-2 ${fieldFrame}`,
    clipped: true,
    quiet: false,
    chevron: true,
  },
  control: { frame: "gap-1.5 pl-3 pr-2.5 hover:bg-surface-2 aria-expanded:bg-surface-2", clipped: false, quiet: true, chevron: true },
  toolbar: {
    frame: "min-w-0 shrink gap-1 pl-2 pr-1.5 hover:bg-surface-2 aria-expanded:bg-surface-2",
    clipped: true,
    quiet: true,
    chevron: true,
  },
  inline: {
    frame: "-ml-2 -mr-1.5 min-w-0 shrink gap-1 pl-2 pr-1.5 hover:bg-surface-2 aria-expanded:bg-surface-2",
    height: 24,
    clipped: true,
    quiet: true,
    chevron: true,
  },
  context: {
    frame: "min-w-0 shrink gap-1.5 pl-1 pr-2 hover:bg-surface-2 aria-expanded:bg-surface-2",
    height: 24,
    clipped: true,
    quiet: true,
    chevron: false,
  },
  add: { frame: "-ml-2 min-w-0 shrink gap-2 px-2 hover:bg-surface-2 aria-expanded:bg-surface-2", height: 24, clipped: false, quiet: true, chevron: false },
};

export const contextTriggerFrame = (capsule: boolean) => `h-6 min-w-0 shrink flex-row items-center gap-1.5 pl-1 pr-2 ${controlCorner(24, capsule)} ${focusRing}`;

export function MenuTrigger(props: MenuTriggerProps) {
  const look = () => triggerLooks[props.variant];
  const clipped = () => look().clipped || props.truncate === true;
  const warning = () => props.detailTone === "warning";
  const picker = () => props.variant === "picker" || props.variant === "field";
  const capsule = CapsuleControls();
  const slot = rowSlot();
  const height = () => look().height ?? (capsule ? 24 : slot.height());
  const refused = TriggerContext().claim();
  const reason = () => refused?.text();
  const iconSize = () => props.variant === "context" ? 16 : besideIcon[height()];
  const asked = signal(false);
  const overflowing = signal(false);
  const size = () => look().quiet && height() === 24 ? "small" : "ui";
  const tip = () => {
    const text = reason();
    if (text) return <Tip label={text} placement="top" />;
    return props.tooltip ?? (props.cut ? <Tip label={props.label ?? ""} shown={[props.label ?? ""]} clipped={overflowing()} onOpenChange={asked.set} /> : undefined);
  };
  return (
    <View
      ref={props.ref}
      testID={props.testID}
      accessibilityLabel={picker() ? [props.label, props.detail, props.detailIcon?.label].filter(Boolean).join(", ") : undefined}
      accessibilityDescription={reason()}
      tooltip={tip()}
      class={`group flex-row items-center ${look().frame} ${control[height()].height} ${controlCorner(height(), capsule)} ${focusRing}`}
      classList={{ "min-w-0 max-w-full shrink": props.truncate === true, "gap-1": picker() && height() === 24, "gap-1.5": picker() && height() === 28 }}
    >
      <If when={reason()} else={
        <If when={props.busy} else={
          <If when={props.icon}>{(name) => <Icon name={name()} size={iconSize()} tone={props.iconTone ?? "3"} hoverTone="1" />}</If>
        }>
          <Spinner size={iconSize()} tone="3" />
        </If>
      }>
        <Icon name="alert-circle" size={iconSize()} tone="destructive" />
      </If>
      {props.leading}
      <If when={!props.bare && props.label}>
        <View class="min-w-0 shrink" classList={{ "hidden @[450px]:flex": props.compactLabel !== undefined, "max-w-40": props.cut === true }}>
          <If when={props.cut} else={
            <Txt size={size()} tone={look().quiet ? "3" : "2"}
              weight={picker() && props.detail ? "medium" : "normal"} lines={clipped() ? 1 : undefined}
              shrink={clipped()} hoverTone={look().clipped ? undefined : "1"}>
              {props.label}
            </Txt>
          }>
            <Widest texts={props.labels ?? []} align="start" size={size()}>
              <ClipText text={props.label ?? ""} middle size={size()} tone={look().quiet ? "3" : "2"} probe={asked()} onClip={overflowing.set} />
            </Widest>
          </If>
        </View>
      </If>
      <If when={props.compactLabel}>
        {(label) => <View class="shrink-0 @[450px]:hidden"><Txt size="small" tone="2">{label()}</Txt></View>}
      </If>
      {props.trailing}
      <If when={props.detail}>
        {(detail) => (
          <View class="min-w-0 flex-row items-center" classList={{ "ml-1 max-w-24 shrink": picker() }}>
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

export type MenuIconTriggerProps = {
  icon: IconName;
  size?: ControlSize;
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
  plain: "hover:bg-surface-2 aria-expanded:bg-surface-2",
  row: "hover:bg-surface-3 aria-expanded:bg-surface-3",
  round: "hover:bg-surface-2 aria-expanded:bg-surface-2",
};

export function MenuIconTrigger(props: MenuIconTriggerProps) {
  const variant = () => props.variant ?? "plain";
  const menu = TriggerContext();
  const label = () => props.label ?? menu.label;
  const slot = rowSlot();
  const height = () => slot.height(props.size);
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
      class={classes("group shrink-0 items-center justify-center", control[height()].square, variant() === "round" ? corner.round : control[height()].corner, iconTriggerLooks[variant()], focusRing)}
      classList={{ "bg-surface-2": variant() === "plain" && props.active === true }}
    >
      <If when={reason()} else={
        <Icon name={props.icon} size={16} tone={tone()} hoverTone={hoverTone()} />
      }>
        <Icon name="alert-circle" size={16} tone="destructive" />
      </If>
    </View>
  );
}

type RowProps = {
  label: string;
  asks?: boolean;
  labels?: readonly string[];
  trailing?: JSX.Element;
  closeOnSelect?: boolean;
  description?: string;
  path?: string;
  hint?: string;
  disabled?: boolean;
  busy?: boolean;
  testID?: string;
  onSelect?: () => void;
  compact?: boolean;
};

export type MenuItemProps = RowProps & { icon: IconName; on?: boolean; destructive?: boolean };
export type ChoiceItemProps = RowProps & { checked?: boolean; many?: boolean; icon?: IconName; leading?: JSX.Element };

type LevelRowProps = RowProps & {
  icon?: IconName;
  leading?: JSX.Element;
  checked?: boolean;
  destructive?: boolean;
  role: "menuitem" | "menuitemradio" | "menuitemcheckbox";
};

function countMark(count: Signal<number>, marked: () => boolean) {
  watch(marked, (on) => {
    if (!on) return;
    count.update((value) => value + 1);
    return () => count.update((value) => value - 1);
  });
}

function useIconSlot(marked: () => boolean): () => boolean {
  const { icons } = menuLevel();
  countMark(icons, marked);
  return () => !marked() && icons() > 0;
}

function Lead(props: LevelRowProps) {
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

function ItemBody(props: LevelRowProps & { probe: boolean; onClip: (clipped: boolean) => void }) {
  const { checks } = menuLevel();
  const checkable = () => props.checked !== undefined;
  countMark(checks, checkable);
  return (
    <>
      <View class="min-w-0 flex-1 gap-0.5">
        <Widest texts={props.labels ?? []} align="start">
          <ClipText text={props.label} probe={props.probe} tone={props.destructive ? "destructive" : "1"} onClip={props.onClip} />
        </Widest>
        <If when={props.description}>{(text) => <Txt size="small" tone="3">{text()}</Txt>}</If>
        <If when={props.path}>{(path) => <Txt size="small" tone="3" lines={1} middle>{path()}</Txt>}</If>
      </View>
      <If when={props.busy || props.trailing}>
        <View class="shrink-0 flex-row items-center gap-1.5 self-center pl-2"><If when={props.busy} else={props.trailing}><Spinner /></If></View>
      </If>
      <If when={checkable() || (props.trailing !== undefined && checks() > 0)}>
        <View class="w-4 shrink-0 items-center justify-center self-center">
          <If when={props.checked === true}>
            <Icon name="check" size={12} tone="1" />
          </If>
        </View>
      </If>
    </>
  );
}

const rowLook = `group flex-row gap-2 px-2 disabled:opacity-40 ${corner.row}`;

const popupRow: Record<"start" | "center", string> = {
  start: "min-h-7 items-start py-[5px]",
  center: "min-h-7 items-center py-[5px]",
};
const sheetRow = `min-h-11 items-center py-2 ${sheetPress} ${focusRing}`;

function rowStates(level: Level, align: "start" | "center", compact?: boolean) {
  const sheet = level.sheet();
  return {
    [popupRow[align]]: !sheet && !compact,
    "min-h-11 items-center py-[3px]": !sheet && compact === true,
    [sheetRow]: sheet,
    hidden: covered(level)(),
  };
}

function RowLight(props: { level: Level; row: MenuRow; testID?: string }) {
  return (
    <If when={props.row.lit() && !props.level.sheet()}>
      <View testID={props.testID ? `${props.testID}-lit` : undefined} class={`absolute inset-0 ${corner.row} ${rowHeld}`} />
    </If>
  );
}

function LevelRow(props: LevelRowProps) {
  const level = menuLevel();
  const label = () => props.asks ? `${props.label}…` : props.label;
  const menu = TriggerContext();
  const off = () => props.disabled === true || level.inPlace() !== null;
  const row = menuRow(level, () => off() ? "off" : "plain");
  const asked = signal(false);
  const clipped = signal(false);
  const compact = () => props.compact === true && (props.description ?? props.path) !== undefined;
  return (
    <BaseMenuItem
      testID={props.testID}
      checked={props.checked}
      role={props.role}
      disabled={off()}
      closeOnSelect={props.closeOnSelect ?? props.role !== "menuitemcheckbox"}
      onSelect={() => {
        noteInput();
        if (props.busy) return;
        const slot = menu.failure();
        if (slot) pressing(slot, () => props.onSelect?.());
        else props.onSelect?.();
      }}
      accessibilityLabel={label()}
      accessibilityDescription={props.description ?? props.path}
      tooltip={props.hint
        ? <Tip label={props.hint} placement="left" />
        : <Tip label={label()} placement="left" shown={[label()]} clipped={clipped()} onOpenChange={asked.set} />}
      indicatorClass="hidden"
      class={rowLook}
      classList={rowStates(level, "start", compact())}
      onMouseMove={row.move}
      onFocusIn={row.focus}
    >
      <RowLight level={level} row={row} testID={props.testID} />
      <Lead {...props} />
      <ItemBody {...props} label={label()} probe={asked()} onClip={clipped.set} />
    </BaseMenuItem>
  );
}

export function MenuItem(props: MenuItemProps) {
  return <LevelRow {...props} checked={props.on} role={props.on === undefined ? "menuitem" : "menuitemcheckbox"} />;
}

export function ChoiceItem(props: ChoiceItemProps) {
  const role = () => {
    if (props.checked === undefined) return "menuitem";
    return props.many ? "menuitemcheckbox" : "menuitemradio";
  };
  return <LevelRow {...props} role={role()} />;
}

export function MenuSeparator(props: { testID?: string }) {
  const level = menuLevel();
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
      class="mx-2 bg-line-1"
      classList={{ "my-0.5 h-px": rule.shown(), "-my-px h-0": !rule.shown(), hidden: hidden() }}
    />
  );
}

export function MenuNote(props: { text: string; tone?: "3" | "warning"; leading?: JSX.Element; detail?: string; testID?: string }) {
  const hidden = covered(menuLevel());
  return (
    <View testID={props.testID} class="flex-row items-center gap-1.5 px-2 pt-1.5 pb-1" classList={{ hidden: hidden() }}>
      <If when={props.leading}>{props.leading}</If>
      <Txt size="small" tone={props.tone ?? "3"} shrink lines={props.tone === "warning" ? undefined : 1}>
        {props.text}
      </Txt>
      <If when={props.detail}>{(detail) => <Txt size="small" tone="warning" shrink lines={1}>{detail()}</Txt>}</If>
    </View>
  );
}

export function MenuList(props: { waiting: boolean; label?: string; testID?: string; children: JSX.Element }) {
  const held = untracked(() => props.waiting);
  return (
    <Scroll scrollbar={scrollbarTheme} smoothWheel class={held ? "h-56" : "max-h-56"} contentClass="gap-0.5" testID={props.testID}>
      {props.children}
      <If when={props.waiting}>
        <SkeletonRows look="menu" icon={false} label={props.label} testID={props.testID ? `${props.testID}-loading` : undefined} />
      </If>
    </Scroll>
  );
}

export type SubMenuProps = {
  label: string;
  icon: IconName | null;
  value?: string;
  values?: readonly string[];
  wide?: boolean;
  dot?: boolean;
  testID?: string;
  children: JSX.Element;
};

function SubRow(props: SubMenuProps) {
  const reserved = useIconSlot(() => props.icon !== null);
  return (
    <>
      <If when={props.icon} else={<If when={reserved()}><View class="w-4 shrink-0" /></If>}>
        {(name) => <Icon name={name()} tone="2" />}
      </If>
      <Txt lines={1} shrink>
        {props.label}
      </Txt>
      <View class="min-w-0 flex-1 flex-row justify-end pl-2">
        <If when={props.value}>
          {(value) => (
            <Widest texts={props.values ?? []} align="end">
              <Txt tone="3" lines={1} shrink>{value()}</Txt>
            </Widest>
          )}
        </If>
      </View>
      <If when={props.dot}>
        <View class="size-[5px] shrink-0 rounded-full bg-fg-3" />
      </If>
      <View class="w-4 shrink-0 items-center"><Icon name="chevron-right" size={12} tone="3" /></View>
    </>
  );
}

function SubTrigger(props: SubMenuProps & { row: MenuRow }) {
  const level = menuLevel();
  const sheet = level.sheet;
  return (
    <View
      testID={props.testID}
      class={`group flex-row items-center gap-2 px-2 ${corner.row}`}
      classList={{
        "min-h-7 py-[5px]": !sheet(),
        [`min-h-11 py-2 ${sheetPress}`]: sheet(),
      }}
      onMouseMove={props.row.move}
      onFocusIn={props.row.focus}
    >
      <RowLight level={level} row={props.row} testID={props.testID} />
      <SubRow {...props} />
    </View>
  );
}

function SubBack(props: { label: string; sheet: boolean }) {
  return (
    <View
      class="flex-row items-center gap-2"
      classList={{ [`min-h-11 px-2 py-2 ${corner.row} ${sheetPress}`]: props.sheet }}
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

function fitsBeside(level: Level): boolean {
  const span = level.span();
  if (!span) return true;
  const need = hoverWidth(menuWidths.max) + submenuOffset;
  const margin = popupMargin();
  return windowSize().width - margin - (span.x + span.width) >= need || span.x - margin >= need;
}

function InPlaceSubMenu(props: SubMenuProps & { id: number }) {
  const level = menuLevel();
  const inner = { ...levelOf(() => false), span: level.span };
  const row = menuRow(level, () => level.inPlace() !== null ? "off" : "plain");
  const back = menuRow(inner, () => inner.inPlace() !== null ? "off" : "plain");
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
        classList={rowStates(level, "center")}
        onMouseMove={row.move}
        onFocusIn={row.focus}
      >
        <RowLight level={level} row={row} testID={props.testID} />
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
              classList={rowStates(inner, "center")}
              onMouseMove={back.move}
              onFocusIn={back.focus}
            >
              <RowLight level={inner} row={back} />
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
  const level = menuLevel();
  const inner = levelOf(level.sheet, level);
  const row = menuRow(level, () => "opens");
  const reset = () => {
    inner.drilled.set(false);
    inner.inPlace.set(null);
  };
  watch(row.opened, (open) => { if (!open) reset(); });
  return (
    <BaseSubmenu
      offset={submenuOffset}
      open={level.sheet() ? undefined : row.opened()}
      trigger={<SubTrigger {...props} row={row} />}
      back={<SubBack label={props.label} sheet />}
      onOpenChange={(event) => {
        if (level.sheet()) {
          level.drilled.set(event.open);
          if (!event.open) reset();
        } else if (event.open) level.light.open(row.key);
        else level.light.close(row.key, event.reason === "hover");
      }}
    >
      <LevelContext.Provider value={inner}>
        <LevelBox level={inner} fit={{ wide: props.wide }} onPlaced={level.sheet() ? undefined : (popup) => {
          placeLevel(inner, popup);
          level.light.card(popup);
        }}>{props.children}</LevelBox>
      </LevelContext.Provider>
    </BaseSubmenu>
  );
}

export function SubMenu(props: SubMenuProps) {
  const level = menuLevel();
  const id = ++nextSubMenu;
  const inPlace = () => !level.sheet() && !fitsBeside(level);
  return (
    <If when={inPlace()} else={<CascadeSubMenu {...props} />}>
      <InPlaceSubMenu {...props} id={id} />
    </If>
  );
}

export function MenuHeader(props: { label: string; action?: string; testID?: string; onAction?: () => void }) {
  const hidden = covered(menuLevel());
  return (
    <View class="h-7 flex-row items-center pl-2 pr-0.5" classList={{ hidden: hidden() }}>
      <Txt size="small" tone="3" grow>
        {props.label}
      </Txt>
      <If when={props.action}>
        {(action) => (
          <BaseButton
            testID={props.testID}
            accessibilityLabel={action()}
            onPress={() => props.onAction?.()}
            class={`group items-center justify-center px-1.5 hover:bg-surface-2 ${control[24].height} ${control[24].corner} ${pressScale}`}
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
