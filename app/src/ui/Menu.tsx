import { context, signal, View, type JSX } from "nsh";
import {
  Button as BaseButton,
  ContextMenu as BaseContextMenu,
  HoverCard as BaseHoverCard,
  Menu as BaseMenu,
  MenuItem as BaseMenuItem,
  MenuSeparator as BaseMenuSeparator,
} from "nsh/base";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { isNarrow } from "./layout";
import { Sheet } from "./Sheet";
import { Txt } from "./Txt";

type Presentation = { sheet: boolean; close: () => void };

const MenuContext = context<Presentation>({ sheet: false, close: () => {} });

export type MenuProps = {
  trigger: JSX.Element;
  label: string;
  align?: "start" | "end";
  placement?: "top" | "bottom";
  width?: "default" | "wide" | "narrow";
  testID?: string;
  children: JSX.Element;
};

export function Menu(props: MenuProps) {
  const open = signal(false);
  return (
    <If
      when={isNarrow()}
      else={
        <BaseMenu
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
      <BaseButton testID={props.testID} accessibilityLabel={props.label} onPress={() => open.set(true)} class="rounded-full">
        {props.trigger}
      </BaseButton>
      <Sheet open={open()} label={props.label} onOpenChange={(next) => open.set(next)}>
        <MenuContext.Provider value={{ sheet: true, close: () => open.set(false) }}>
          <View class="px-2">{props.children}</View>
        </MenuContext.Provider>
      </Sheet>
    </If>
  );
}

export type ContextMenuProps = {
  trigger: JSX.Element;
  disabled?: boolean;
  children: JSX.Element;
  onOpenChange?: (open: boolean) => void;
};

export function ContextMenu(props: ContextMenuProps) {
  return (
    <BaseContextMenu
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
  onOpenChange: (open: boolean) => void;
};

export function HoverCard(props: HoverCardProps) {
  return (
    <BaseHoverCard
      open={props.open}
      onOpenChange={(event) => props.onOpenChange(event.open)}
      placement="right"
      align="start"
      offset={10}
      openDelay={550}
      closeDelay={60}
      trigger={props.trigger}
      popupClass="rounded-(--radius-menu) border border-line-1 bg-raised px-3 py-2.5 shadow-lg transition-opacity duration-100"
      popupStartingClass="opacity-0"
      popupEndingClass="opacity-0"
    >
      <View class="w-[240px] gap-1.5">{props.children}</View>
    </BaseHoverCard>
  );
}

export type MenuTriggerProps = {
  label: string;
  leading?: JSX.Element;
  testID?: string;
  hideChevron?: boolean;
};

export function MenuTrigger(props: MenuTriggerProps) {
  return (
    <View
      testID={props.testID}
      class="group h-[26px] shrink-0 flex-row items-center gap-1.5 rounded-full px-2 hover:bg-surface-2 aria-expanded:bg-surface-2"
    >
      {props.leading}
      <Txt tone="2" hoverTone="1">
        {props.label}
      </Txt>
      <If when={!props.hideChevron}>
        <Icon name="chevron-down" size={12} tone="4" hoverTone="2" />
      </If>
    </View>
  );
}

export type MenuItemProps = {
  label: string;
  icon?: IconName;
  description?: string;
  checked?: boolean;
  checkable?: boolean;
  disabled?: boolean;
  testID?: string;
  onSelect?: () => void;
};

function Check(props: { on: boolean }) {
  return (
    <View class="w-3 shrink-0 items-center justify-center pt-[3px]">
      <If when={props.on}>
        <Icon name="check" size={12} tone="1" />
      </If>
    </View>
  );
}

function Lead(props: MenuItemProps) {
  return (
    <If when={props.icon} else={<Check on={props.checked === true} />}>
      {(name) => (
        <View class="shrink-0 pt-0.5">
          <Icon name={name()} size={14} tone="2" />
        </View>
      )}
    </If>
  );
}

function ItemBody(props: MenuItemProps) {
  return (
    <View class="flex-1 gap-0.5">
      <Txt>{props.label}</Txt>
      <If when={props.description}>{(text) => <Txt size="small" tone="3">{text()}</Txt>}</If>
    </View>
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
