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
import { isNarrow } from "./layout";
import { Sheet } from "./Sheet";
import { Tip } from "./Tip";
import { Txt } from "./Txt";

type Presentation = { sheet: boolean; close: () => void };

const MenuContext = context<Presentation>({ sheet: false, close: () => {} });

export type MenuProps = {
  trigger: JSX.Element;
  label: string;
  align?: "start" | "end";
  placement?: "top" | "bottom";
  width?: "default" | "wide" | "narrow";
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
    <If
      when={isNarrow()}
      else={
        <BaseMenu
          onOpenChange={(event) => changeOpen(event.open)}
          offset={6}
          align={props.align ?? "start"}
          placement={props.placement ?? "bottom"}
          trigger={props.trigger}
          popupClass="rounded-(--radius-menu) border border-line-1 bg-raised p-[5px] shadow-lg transition-all duration-100"
          popupStartingClass="opacity-0 -translate-y-1"
          popupEndingClass="opacity-0"
          backdropClass="bg-scrim"
        >
          <View
            classList={{
              "w-[286px]": props.width === undefined || props.width === "default",
              "w-[330px]": props.width === "wide",
              "w-[220px]": props.width === "narrow",
            }}
          >
            {props.children}
          </View>
        </BaseMenu>
      }
    >
      <BaseButton testID={props.testID} accessibilityLabel={props.label} hitSlop={props.hitSlop} onPress={() => changeOpen(true)} class="cursor-pointer rounded-full focus-visible:ring-2 focus-visible:ring-focus">
        {props.trigger}
      </BaseButton>
      <Sheet open={open()} label={props.label} onOpenChange={changeOpen}>
        <MenuContext.Provider value={{ sheet: true, close: () => changeOpen(false) }}>
          <View class="px-2">{props.children}</View>
        </MenuContext.Provider>
      </Sheet>
    </If>
  );
}

export type ContextMenuProps = {
  trigger: JSX.Element;
  open?: boolean;
  disabled?: boolean;
  children: JSX.Element;
  onOpenChange?: (open: boolean) => void;
};

export function ContextMenu(props: ContextMenuProps) {
  return (
    <BaseContextMenu
      open={props.open}
      disabled={props.disabled}
      offset={2}
      trigger={props.trigger}
      onOpenChange={(event) => props.onOpenChange?.(event.open)}
      popupClass="rounded-(--radius-menu) border border-line-1 bg-raised p-[5px] shadow-lg transition-opacity duration-100"
      popupStartingClass="opacity-0"
      popupEndingClass="opacity-0"
      backdropClass="bg-scrim"
    >
      <View class="w-[200px]">{props.children}</View>
    </BaseContextMenu>
  );
}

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
      openDelay={props.compact ? 0 : 550}
      closeDelay={props.compact ? 0 : 60}
      trigger={props.trigger}
      popupClass={
        props.compact
          ? "rounded-lg border border-line-1 bg-raised px-2.5 py-2 shadow-md transition-opacity duration-75"
          : "rounded-(--radius-menu) border border-line-1 bg-raised px-3 py-2.5 shadow-lg transition-opacity duration-100"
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

export type MenuTriggerProps = {
  label?: string;
  variant?: "pill" | "picker" | "control" | "inline";
  icon?: IconName;
  leading?: JSX.Element;
  trailing?: JSX.Element;
  detail?: string;
  detailTone?: "3" | "warning";
  detailTestID?: string;
  detailIcon?: IconName;
  testID?: string;
};

export function MenuTrigger(props: MenuTriggerProps) {
  const variant = () => props.variant ?? "pill";
  const clipped = () => variant() === "picker" || variant() === "inline";
  return (
    <View
      testID={props.testID}
      accessibilityLabel={variant() === "picker" ? props.label : undefined}
      class="group flex-row items-center"
      classList={{
        "h-[26px] shrink-0 gap-1.5 rounded-full px-2 hover:bg-surface-2 aria-expanded:bg-surface-2": variant() === "pill",
        "h-6 max-w-[240px] shrink gap-1 rounded-full pl-2 pr-1.5 transition-colors duration-100 hover:bg-surface-2 aria-expanded:bg-surface-3": variant() === "picker",
        "h-7 gap-1.5 rounded-full px-2.5 hover:bg-surface-2 aria-expanded:bg-surface-2": variant() === "control",
        "-mx-1.5 h-6 min-w-0 shrink gap-1 rounded-md px-1.5 transition-colors duration-100 hover:bg-surface-2 aria-expanded:bg-surface-3": variant() === "inline",
      }}
    >
      <If when={props.icon}>{(name) => <Icon name={name()} size={14} tone="3" hoverTone="1" />}</If>
      {props.leading}
      <If when={props.label}>
        <If
          when={clipped()}
          else={
            <Txt size={variant() === "control" ? "small" : "ui"} tone={variant() === "control" ? "3" : "2"} hoverTone="1">
              {props.label}
            </Txt>
          }
        >
          <Txt size={variant() === "inline" ? "small" : "ui"} tone={variant() === "inline" ? "3" : "2"} lines={1} shrink>
            {props.label}
          </Txt>
        </If>
      </If>
      {props.trailing}
      <If when={props.detail}>
        {(detail) => (
          <Txt size={props.detailTone === "warning" ? "small" : "ui"} tone={props.detailTone ?? "3"} lines={props.detailTone === "warning" ? 1 : undefined} testID={props.detailTestID}>
            {detail()}
          </Txt>
        )}
      </If>
      <If when={props.detailIcon}>{(name) => <Icon name={name()} size={14} tone="3" />}</If>
      <Icon name="chevron-down" size={12} tone={clipped() ? "3" : "4"} hoverTone={variant() === "pill" ? "2" : undefined} />
    </View>
  );
}

export type MenuIconTriggerProps = {
  icon: IconName;
  size?: 24 | 26 | 28;
  iconSize?: 14 | 16;
  variant?: "plain" | "row" | "round";
  active?: boolean;
  label?: string;
  description?: string;
  testID?: string;
};

export function MenuIconTrigger(props: MenuIconTriggerProps) {
  const variant = () => props.variant ?? "plain";
  const size = () => props.size ?? 28;
  return (
    <View
      testID={props.testID}
      accessibilityLabel={props.label}
      accessibilityDescription={props.description}
      class="group shrink-0 items-center justify-center"
      classList={{
        "size-7": size() === 28,
        "size-[26px]": size() === 26,
        "size-6": size() === 24,
        "rounded-(--radius-row) hover:bg-surface-2 aria-expanded:bg-surface-3": variant() === "plain",
        "bg-surface-2": variant() === "plain" && props.active === true,
        "rounded-(--radius-row) hover:bg-surface-3 aria-expanded:bg-surface-3": variant() === "row",
        "rounded-full bg-surface-3 transition-colors duration-100 hover:bg-surface-4 aria-expanded:bg-surface-4": variant() === "round",
      }}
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
  checkable?: boolean;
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
      <If when={props.checkable === true}>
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
  return (
    <If
      when={presentation.sheet}
      else={
        <BaseMenuItem
          testID={props.testID}
          checked={props.checkable ? props.checked === true : undefined}
          role={props.checkable ? "menuitemradio" : "menuitem"}
          disabled={props.disabled}
          closeOnSelect={props.closeOnSelect}
          onSelect={props.onSelect}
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
          props.onSelect?.();
          presentation.close();
        }}
        class="min-h-11 flex-row items-center gap-2 rounded-(--radius-row) px-[9px] py-2 active:bg-surface-2 focus-visible:ring-2 focus-visible:ring-focus disabled:opacity-40"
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

export function MenuNote(props: { text: string }) {
  return (
    <View class="px-[9px] pt-1.5 pb-1">
      <Txt size="small" tone="3">
        {props.text}
      </Txt>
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
