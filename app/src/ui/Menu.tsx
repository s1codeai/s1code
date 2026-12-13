import { context, signal, View, type JSX, type Point, type Signal } from "nsh";
import {
  Button as BaseButton,
  ContextMenu as BaseContextMenu,
  Menu as BaseMenu,
  MenuItem as BaseMenuItem,
  MenuSeparator as BaseMenuSeparator,
  Submenu as BaseSubmenu,
} from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { isNarrow, popupMargin } from "./layout";
import { boxSize, classes, focusRing, floating } from "./styles";
import { ease } from "./motion";
import { Tip } from "./Tip";
import { DialogToasts } from "./Toast";
import { Txt } from "./Txt";
import { noteInput } from "../lib/input";

const SheetContext = context<() => boolean>(() => false);
const DrilledContext = context<Signal<boolean> | null>(null);

function coveredBySubmenu(): () => boolean {
  const sheet = SheetContext();
  const drilled = DrilledContext();
  return () => sheet() && drilled?.() === true;
}

const TriggerContext = context<{ label?: string; open: () => boolean }>({ open: () => false });

export type MenuProps = {
  trigger: JSX.Element;
  label: string;
  align?: "start" | "end";
  placement?: "top" | "bottom";
  width?: "default" | "wide" | "narrow" | "details";
  onOpenChange?: (open: boolean) => void;
  children: JSX.Element;
};

const popupLook = `rounded-(--radius-menu) ${floating} p-[5px] shadow-lg transition ${ease.snap}`;
const sheetLook = "max-h-[80%] rounded-t-[18px] border-t border-line-1 bg-raised px-2 pb-4 shadow-xl";

export function Menu(props: MenuProps) {
  const open = signal(false);
  const drilled = signal(false);
  const sheet = () => isNarrow();
  return (
    <TriggerContext.Provider value={{ label: props.label, open }}>
      <BaseMenu
        presentation={sheet() ? "sheet" : "popover"}
        onOpenChange={(event) => {
          open.set(event.open);
          if (!event.open) drilled.set(false);
          props.onOpenChange?.(event.open);
        }}
        offset={6}
        margin={popupMargin()}
        align={props.align ?? "start"}
        placement={props.placement ?? "bottom"}
        trigger={props.trigger}
        popupClass={sheet() ? sheetLook : popupLook}
        popupStartingClass="opacity-0 scale-[0.97]"
        popupEndingClass="opacity-0 scale-[0.99]"
        backdropClass="bg-scrim"
        grabber
        grabberClass="mx-auto mt-2 mb-1 h-1 w-[34px] rounded-full bg-line-2"
      >
        <SheetContext.Provider value={sheet}>
          <DrilledContext.Provider value={drilled}>
            <View
              classList={{
                "w-[286px]": !sheet() && (props.width === undefined || props.width === "default"),
                "w-[330px]": !sheet() && props.width === "wide",
                "w-[220px]": !sheet() && props.width === "narrow",
                "w-[272px]": !sheet() && props.width === "details",
              }}
            >
              {props.children}
            </View>
          </DrilledContext.Provider>
          <If when={sheet()}><DialogToasts /></If>
        </SheetContext.Provider>
      </BaseMenu>
    </TriggerContext.Provider>
  );
}

export type ContextMenuProps = {
  trigger?: JSX.Element;
  anchorPoint?: Point | null;
  open?: boolean;
  children: JSX.Element;
  onOpenChange?: (open: boolean) => void;
};

export function ContextMenu(props: ContextMenuProps) {
  const open = signal(false);
  return (
    <TriggerContext.Provider value={{ open: () => props.open ?? open() }}>
      <BaseContextMenu
        open={props.open}
        class={props.trigger === undefined ? "absolute left-0 top-0" : undefined}
        offset={2}
        margin={popupMargin()}
        trigger={props.trigger ?? <View class="absolute size-0" style={{ left: props.anchorPoint?.x, top: props.anchorPoint?.y, pointerEvents: "none" }} />}
        onOpenChange={(event) => {
          open.set(event.open);
          props.onOpenChange?.(event.open);
        }}
        presentation="popover"
        popupClass={popupLook}
        popupStartingClass="opacity-0 scale-[0.97]"
        popupEndingClass="opacity-0 scale-[0.99]"
      >
        <View class="w-[200px]">{props.children}</View>
      </BaseContextMenu>
    </TriggerContext.Provider>
  );
}

export const menuTriggerOpen = () => TriggerContext().open();

type MenuTriggerVariant = "picker" | "control" | "inline" | "toolbar";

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
  detailIcon?: IconName;
  testID?: string;
};

const triggerLooks: Record<MenuTriggerVariant, { frame: string; clipped: boolean; quiet: boolean }> = {
  picker: {
    frame: "h-6 max-w-[240px] shrink gap-1 rounded-full pl-2 pr-1.5 transition-colors duration-100 hover:bg-surface-2 aria-expanded:bg-surface-3",
    clipped: true,
    quiet: false,
  },
  control: { frame: "h-7 gap-1.5 rounded-full px-2.5 hover:bg-surface-2 aria-expanded:bg-surface-2", clipped: false, quiet: true },
  toolbar: {
    frame: "h-6 min-w-0 shrink gap-1 rounded-md px-1.5 transition-colors duration-100 hover:bg-surface-2 aria-expanded:bg-surface-3",
    clipped: true,
    quiet: true,
  },
  inline: {
    frame: "-mx-1.5 h-6 min-w-0 shrink gap-1 rounded-md px-1.5 transition-colors duration-100 hover:bg-surface-2 aria-expanded:bg-surface-3",
    clipped: true,
    quiet: true,
  },
};

export function MenuTrigger(props: MenuTriggerProps) {
  const look = () => triggerLooks[props.variant];
  const warning = () => props.detailTone === "warning";
  const picker = () => props.variant === "picker";
  return (
    <View
      testID={props.testID}
      accessibilityLabel={picker() ? [props.label, props.detail].filter(Boolean).join(", ") : undefined}
      tooltip={props.tooltip}
      class={`group flex-row items-center ${look().frame}`}
    >
      <If when={props.icon}>{(name) => <Icon name={name()} size={14} tone="3" hoverTone="1" />}</If>
      {props.leading}
      <If when={props.label}>
        <Txt
          size={look().quiet ? "small" : "ui"}
          tone={look().quiet ? "3" : "2"}
          weight={picker() && props.detail ? "medium" : "normal"}
          lines={look().clipped ? 1 : undefined}
          shrink={look().clipped}
          hoverTone={look().clipped ? undefined : "1"}
        >
          {props.label}
        </Txt>
      </If>
      {props.trailing}
      <If when={props.detail}>
        {(detail) => (
          <View class="min-w-0 flex-row items-center" classList={{ "max-w-[96px] shrink": picker() }}>
            <If when={picker()}><View class="ml-0.5 mr-1.5 h-3 w-px shrink-0 bg-line-2" /></If>
            <Txt size={warning() || picker() ? "small" : "ui"} tone={props.detailTone ?? "3"} lines={1} shrink testID={props.detailTestID}>
              {detail()}
            </Txt>
          </View>
        )}
      </If>
      <If when={props.detailIcon}>{(name) => <Icon name={name()} size={14} tone="3" />}</If>
      <Icon name="chevron-down" size={12} tone={look().clipped ? "3" : "4"} />
    </View>
  );
}

type MenuIconTriggerVariant = "plain" | "row" | "round";

export type MenuIconTriggerProps = {
  icon: IconName;
  size?: 24 | 26 | 28;
  iconSize?: 14 | 16;
  variant?: MenuIconTriggerVariant;
  active?: boolean;
  label?: string;
  description?: string;
  tooltip?: JSX.Element;
  hitSlop?: number;
  testID?: string;
};

const iconTriggerLooks: Record<MenuIconTriggerVariant, string> = {
  plain: "rounded-(--radius-row) hover:bg-surface-2 aria-expanded:bg-surface-3",
  row: "rounded-(--radius-row) hover:bg-surface-3 aria-expanded:bg-surface-3",
  round: "rounded-full bg-surface-3 transition-colors duration-100 hover:bg-surface-4 aria-expanded:bg-surface-4",
};

export function MenuIconTrigger(props: MenuIconTriggerProps) {
  const variant = () => props.variant ?? "plain";
  const menu = TriggerContext();
  const label = () => props.label ?? menu.label;
  const tip = () => {
    const text = label();
    if (menu.open()) return undefined;
    return props.tooltip ?? (text ? <Tip label={text} /> : undefined);
  };
  return (
    <View
      testID={props.testID}
      accessibilityLabel={label()}
      tooltip={tip()}
      accessibilityDescription={props.description}
      hitSlop={props.hitSlop}
      class={classes("group shrink-0 items-center justify-center", boxSize[props.size ?? 28], iconTriggerLooks[variant()])}
      classList={{ "bg-surface-2": variant() === "plain" && props.active === true }}
    >
      <Icon
        name={props.icon}
        size={props.iconSize ?? 16}
        tone={props.active === true ? "1" : "3"}
        hoverTone={variant() === "round" ? "2" : "1"}
      />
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
};

function Lead(props: MenuItemProps) {
  return (
    <If when={props.leading === undefined} else={<View class="w-4 shrink-0 items-center justify-center pt-px">{props.leading}</View>}>
      <If when={props.icon}>
        {(name) => (
          <View class="shrink-0 pt-px">
            <Icon name={name()} tone={props.destructive ? "destructive" : "2"} />
          </View>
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

export function MenuItem(props: MenuItemProps) {
  const sheet = SheetContext();
  const role = () => {
    if (props.checkable === "multiple") return "menuitemcheckbox";
    return props.checkable ? "menuitemradio" : "menuitem";
  };
  return (
    <BaseMenuItem
      testID={props.testID}
      checked={props.checkable ? props.checked === true : undefined}
      role={role()}
      disabled={props.disabled}
      closeOnSelect={props.closeOnSelect}
      onSelect={() => {
        noteInput();
        props.onSelect?.();
      }}
      accessibilityLabel={props.label}
      accessibilityDescription={props.description}
      indicatorClass="hidden"
      class="group flex-row gap-2 rounded-(--radius-row) px-[9px] disabled:opacity-40"
      classList={{
        "items-start py-1.5 hover:bg-surface-2 focus:bg-surface-2 active:bg-surface-3": !sheet(),
        [`min-h-11 items-center py-2 active:bg-surface-2 ${focusRing}`]: sheet(),
      }}
    >
      <Lead {...props} />
      <ItemBody {...props} />
    </BaseMenuItem>
  );
}

export function MenuSeparator() {
  return <BaseMenuSeparator class="mx-[9px] my-[5px] h-px bg-line-1" />;
}

export function MenuNote(props: { text: string; tone?: "3" | "warning"; leading?: JSX.Element; detail?: string; testID?: string }) {
  const covered = coveredBySubmenu();
  return (
    <View testID={props.testID} class="flex-row items-center gap-1.5 px-[9px] pt-1.5 pb-1" classList={{ hidden: covered() }}>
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
  dot?: boolean;
  testID?: string;
  children: JSX.Element;
};

function SubTrigger(props: SubMenuProps) {
  const sheet = SheetContext();
  return (
    <View
      testID={props.testID}
      class="group flex-row items-center gap-2 rounded-(--radius-row) px-[9px]"
      classList={{
        "py-1.5 hover:bg-surface-2 focus:bg-surface-2 aria-expanded:bg-surface-2": !sheet(),
        "min-h-11 py-2 active:bg-surface-2": sheet(),
      }}
    >
      <If when={props.icon}>
        {(name) => <Icon name={name()} tone="2" />}
      </If>
      <Txt grow lines={1}>
        {props.label}
      </Txt>
      <If when={props.value}>
        {(value) => (
          <Txt tone="3" lines={1}>
            {value()}
          </Txt>
        )}
      </If>
      <If when={props.dot}>
        <View class="size-[5px] rounded-full bg-fg-3" />
      </If>
      <Icon name="chevron-right" size={12} tone="3" />
    </View>
  );
}

function SubBack(props: { label: string }) {
  return (
    <View class="min-h-11 flex-row items-center gap-2 rounded-(--radius-row) px-[9px] py-2 active:bg-surface-2">
      <Icon name="chevron-left" size={12} tone="3" />
      <Txt tone="3" grow lines={1}>
        {props.label}
      </Txt>
    </View>
  );
}

export function SubMenu(props: SubMenuProps) {
  const sheet = SheetContext();
  const around = DrilledContext();
  const drilled = signal(false);
  return (
    <BaseSubmenu
      offset={4}
      trigger={<SubTrigger {...props} />}
      back={<SubBack label={props.label} />}
      onOpenChange={(event) => {
        around?.set(event.open);
        if (!event.open) drilled.set(false);
      }}
    >
      <DrilledContext.Provider value={drilled}>
        <View classList={{ "w-[220px]": !sheet() }}>{props.children}</View>
      </DrilledContext.Provider>
    </BaseSubmenu>
  );
}

export function MenuHeader(props: { label: string; action?: string; testID?: string; onAction?: () => void }) {
  const covered = coveredBySubmenu();
  return (
    <View class="h-7 flex-row items-center pl-[9px] pr-1" classList={{ hidden: covered() }}>
      <Txt size="small" tone="3" grow>
        {props.label}
      </Txt>
      <If when={props.action}>
        {(action) => (
          <BaseButton
            testID={props.testID}
            accessibilityLabel={action()}
            onPress={() => props.onAction?.()}
            class="group h-6 items-center justify-center rounded-(--radius-row) px-1.5 hover:bg-surface-2"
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
