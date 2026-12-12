import { context, signal, View, type JSX } from "nsh";
import {
  Button as BaseButton,
  ContextMenu as BaseContextMenu,
  HoverCard as BaseHoverCard,
  Menu as BaseMenu,
  MenuItem as BaseMenuItem,
  MenuSeparator as BaseMenuSeparator,
  Submenu as BaseSubmenu,
} from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { isNarrow, popupMargin } from "./layout";
import { Sheet } from "./Sheet";
import { boxSize, classes, focusRing, floating } from "./styles";
import { ease } from "./motion";
import { Tip } from "./Tip";
import { Txt } from "./Txt";
import { noteInput } from "../lib/input";

type Presentation = { sheet: boolean; close: () => void };

const MenuContext = context<Presentation>({ sheet: false, close: () => {} });
const TriggerContext = context<{ label?: string; open: () => boolean }>({ open: () => false });

export type MenuProps = {
  trigger: JSX.Element;
  label: string;
  align?: "start" | "end";
  placement?: "top" | "bottom";
  width?: "default" | "wide" | "narrow" | "details";
  hitSlop?: number;
  onOpenChange?: (open: boolean) => void;
  testID?: string;
  children: JSX.Element;
};

export function Menu(props: MenuProps) {
  const open = signal(false);
  const changeOpen = (next: boolean) => {
    open.set(next);
    props.onOpenChange?.(next);
  };
  return (
    <TriggerContext.Provider value={{ label: props.label, open }}>
      <If
        when={isNarrow()}
        else={
          <BaseMenu
            onOpenChange={(event) => changeOpen(event.open)}
            offset={6}
            margin={popupMargin()}
            align={props.align ?? "start"}
            placement={props.placement ?? "bottom"}
            trigger={props.trigger}
            popupClass={`rounded-(--radius-menu) ${floating} p-[5px] shadow-lg transition ${ease.snap}`}
            popupStartingClass="opacity-0 scale-[0.97]"
            popupEndingClass="opacity-0 scale-[0.99]"
            backdropClass="bg-scrim"
          >
            <View
              classList={{
                "w-[286px]": props.width === undefined || props.width === "default",
                "w-[330px]": props.width === "wide",
                "w-[220px]": props.width === "narrow",
                "w-[272px]": props.width === "details",
              }}
            >
              {props.children}
            </View>
          </BaseMenu>
        }
      >
        <BaseButton testID={props.testID} accessibilityLabel={props.label} hitSlop={props.hitSlop} onPress={() => changeOpen(true)} class={`cursor-pointer rounded-full ${focusRing}`}>
          {props.trigger}
        </BaseButton>
        <Sheet open={open()} label={props.label} onOpenChange={changeOpen}>
          <MenuContext.Provider value={{ sheet: true, close: () => changeOpen(false) }}>
            <View class="px-2">{props.children}</View>
          </MenuContext.Provider>
        </Sheet>
      </If>
    </TriggerContext.Provider>
  );
}

export type ContextMenuProps = {
  trigger: JSX.Element;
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
        offset={2}
        margin={popupMargin()}
        trigger={props.trigger}
        onOpenChange={(event) => {
          open.set(event.open);
          props.onOpenChange?.(event.open);
        }}
        popupClass={`rounded-(--radius-menu) ${floating} p-[5px] shadow-lg transition ${ease.snap}`}
        popupStartingClass="opacity-0 scale-[0.97]"
        popupEndingClass="opacity-0 scale-[0.99]"
        backdropClass="bg-scrim"
      >
        <View class="w-[200px]">{props.children}</View>
      </BaseContextMenu>
    </TriggerContext.Provider>
  );
}

export const menuTriggerOpen = () => TriggerContext().open();

export type HoverCardProps = {
  open: boolean;
  trigger: JSX.Element;
  children: JSX.Element;
  compact?: boolean;
  placement?: "left" | "right";
  onOpenChange: (open: boolean) => void;
};

export function HoverCard(props: HoverCardProps) {
  return (
    <BaseHoverCard
      open={props.open}
      onOpenChange={(event) => props.onOpenChange(event.open)}
      placement={props.placement ?? "right"}
      align={props.compact ? "center" : "start"}
      offset={props.compact ? 6 : 10}
      margin={popupMargin()}
      openDelay={props.compact ? 0 : 550}
      closeDelay={props.compact ? 0 : 60}
      trigger={props.trigger}
      popupClass={
        props.compact
          ? `rounded-lg ${floating} px-2.5 py-2 shadow-md transition-opacity duration-75`
          : `rounded-(--radius-menu) ${floating} px-3 py-2.5 shadow-lg transition-opacity duration-100`
      }
      popupStartingClass="opacity-0"
      popupEndingClass="opacity-0"
    >
      <View class="gap-1" classList={{ "w-[240px] gap-1.5": !props.compact, "max-w-[260px]": props.compact === true }}>
        {props.children}
      </View>
    </BaseHoverCard>
  );
}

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
    return text && !menu.open() ? <Tip label={text} /> : undefined;
  };
  return (
    <View
      testID={props.testID}
      accessibilityLabel={label()}
      tooltip={tip()}
      accessibilityDescription={props.description}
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
  const presentation = MenuContext();
  const role = () => {
    if (props.checkable === "multiple") return "menuitemcheckbox";
    return props.checkable ? "menuitemradio" : "menuitem";
  };
  return (
    <If
      when={presentation.sheet}
      else={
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
          class="group flex-row items-start gap-2 rounded-(--radius-row) px-[9px] py-1.5 hover:bg-surface-2 focus:bg-surface-2 active:bg-surface-3 disabled:opacity-40"
        >
          <Lead {...props} />
          <ItemBody {...props} />
        </BaseMenuItem>
      }
    >
      <BaseButton
        testID={props.testID}
        disabled={props.disabled}
        selected={props.checked === true}
        accessibilityLabel={props.label}
        onPress={() => {
          noteInput();
          props.onSelect?.();
          if (props.checkable !== "multiple" || props.closeOnSelect !== false) presentation.close();
        }}
        class={`min-h-11 flex-row items-center gap-2 rounded-(--radius-row) px-[9px] py-2 active:bg-surface-2 ${focusRing} disabled:opacity-40`}
      >
        <Lead {...props} />
        <ItemBody {...props} />
      </BaseButton>
    </If>
  );
}

export function MenuSeparator() {
  const presentation = MenuContext();
  return (
    <If when={presentation.sheet} else={<BaseMenuSeparator class="mx-[9px] my-[5px] h-px bg-line-1" />}>
      <View class="mx-[9px] my-[5px] h-px bg-line-1" />
    </If>
  );
}

export function MenuNote(props: { text: string; tone?: "3" | "warning"; leading?: JSX.Element; detail?: string; testID?: string }) {
  return (
    <View testID={props.testID} class="flex-row items-center gap-1.5 px-[9px] pt-1.5 pb-1">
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
  return (
    <View
      testID={props.testID}
      class="group flex-row items-center gap-2 rounded-(--radius-row) px-[9px] py-1.5 hover:bg-surface-2 focus:bg-surface-2 aria-expanded:bg-surface-2"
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

export function SubMenu(props: SubMenuProps) {
  const presentation = MenuContext();
  return (
    <If
      when={presentation.sheet}
      else={
        <BaseSubmenu offset={4} trigger={<SubTrigger {...props} />}>
          <View class="w-[220px]">{props.children}</View>
        </BaseSubmenu>
      }
    >
      <MenuNote text={props.label} />
      {props.children}
    </If>
  );
}

export function MenuHeader(props: { label: string; action?: string; testID?: string; onAction?: () => void }) {
  return (
    <View class="h-7 flex-row items-center pl-[9px] pr-1">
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
