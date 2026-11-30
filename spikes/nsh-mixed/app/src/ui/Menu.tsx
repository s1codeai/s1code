import { Text, View, type JSX } from "nsh";
import { Menu as BaseMenu, MenuItem as BaseMenuItem, MenuSeparator as BaseMenuSeparator, Submenu as BaseSubmenu } from "nsh/base";

export function MenuTrigger(props: { label: string; testID?: string }) {
  return (
    <View
      testID={props.testID}
      class="group h-7 flex-row items-center rounded-full px-3 hover:bg-surface-1 aria-expanded:bg-surface-3"
    >
      <Text class="text-[13px] leading-[18px] font-medium text-text-2 group-hover:text-text-1 group-aria-expanded:text-text-1">
        {props.label}
      </Text>
    </View>
  );
}

export function Menu(props: { trigger: JSX.Element; children: JSX.Element }) {
  return (
    <BaseMenu
      offset={6}
      align="end"
      trigger={props.trigger}
      popupClass="min-w-60 rounded-(--radius-menu) border border-line-1 bg-raised p-1 shadow-lg transition-all duration-100"
      popupStartingClass="opacity-0 -translate-y-1"
      popupEndingClass="opacity-0"
      backdropClass="bg-ink/20"
    >
      {props.children}
    </BaseMenu>
  );
}

export type MenuItemProps = {
  label: string;
  description?: string;
  checked?: boolean;
  radio?: boolean;
  disabled?: boolean;
  keepOpen?: boolean;
  testID?: string;
  onSelect?: () => void;
};

export function MenuItem(props: MenuItemProps) {
  return (
    <BaseMenuItem
      testID={props.testID}
      checked={props.checked}
      role={props.radio ? "menuitemradio" : props.checked === undefined ? "menuitem" : "menuitemcheckbox"}
      disabled={props.disabled}
      closeOnSelect={!props.keepOpen}
      onSelect={props.onSelect}
      indicatorClass="w-3 items-center justify-center opacity-0 checked:opacity-100"
      indicator={<View class="size-1.5 rounded-full bg-text-1" />}
      class="group flex-row items-center gap-2 rounded-(--radius-row) px-2 py-1.5 hover:bg-surface-1 focus:bg-surface-1 active:bg-surface-2 disabled:opacity-40"
    >
      <View class="flex-1 gap-0.5">
        <Text class="text-[13px] leading-[18px] text-text-1 group-checked:font-semibold">{props.label}</Text>
        <If when={props.description}>
          {(description) => <Text class="text-[12px] leading-[16px] text-text-3">{description()}</Text>}
        </If>
      </View>
    </BaseMenuItem>
  );
}

export function Submenu(props: { label: string; children: JSX.Element }) {
  return (
    <BaseSubmenu
      offset={4}
      trigger={
        <View class="flex-row items-center gap-2 rounded-(--radius-row) px-2 py-1.5 pl-7 hover:bg-surface-1 aria-expanded:bg-surface-2">
          <Text class="flex-1 text-[13px] leading-[18px] text-text-1">{props.label}</Text>
          <View class="size-1.5 rotate-45 border-t border-r border-text-3" />
        </View>
      }
      back={
        <View class="flex-row items-center gap-2 px-2 py-1.5">
          <Text class="text-[13px] leading-[18px] text-text-3">{props.label}</Text>
        </View>
      }
    >
      {props.children}
    </BaseSubmenu>
  );
}

export function MenuSeparator() {
  return <BaseMenuSeparator class="my-1 h-px bg-line-1" />;
}

export function MenuLabel(props: { label: string }) {
  return <Text class="px-2 pt-1.5 pb-0.5 pl-7 text-[12px] leading-[16px] text-text-4">{props.label}</Text>;
}
