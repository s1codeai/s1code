import { signal, View, type JSX } from "nsh";
import { Command, Dialog as BaseDialog, type CommandEntry, type CommandGroup, type CommandItem } from "nsh/base";
import { control, corner } from "./control";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { floating, focusRing, pressScale } from "./styles";
import { Txt } from "./Txt";
import { DialogNotices } from "./TopNotice";

export type { CommandEntry, CommandGroup, CommandItem };

const anchoredListHeight = 248;

export type PaletteAction = { icon: IconName; label: string; testID: string; onPress: () => void };

export type CommandPaletteProps = {
  open: boolean;
  items: CommandItem[];
  query: string;
  placeholder: string;
  accessibilityLabel: string;
  empty: JSX.Element;
  testID?: string;
  listTestID?: string;
  filterable?: boolean;
  separated?: boolean;
  loading?: boolean;
  anchored?: boolean;
  maxHeight?: number;
  listHeight?: number;
  header?: JSX.Element;
  footer?: JSX.Element;
  action?: PaletteAction;
  searchPrefix?: JSX.Element;
  renderItem: (entry: CommandEntry) => JSX.Element;
  renderGroup?: (group: CommandGroup) => JSX.Element;
  onHighlightChange?: (id: string | null) => void;
  onOpenChange: (open: boolean) => void;
  onQueryChange: (query: string) => void;
  onSelect: (id: string) => void;
};

export function CommandPalette(props: CommandPaletteProps) {
  const onAction = signal(false);
  const list = (
      <Command
        testID={props.listTestID}
        items={props.items}
        query={props.query}
        filterable={props.filterable}
        loading={props.loading}
        autoFocus
        separator={props.separated === true}
        separatorClass="mx-2.5 my-[5px] h-px bg-line-1"
        placeholder={props.placeholder}
        accessibilityLabel={props.accessibilityLabel}
        searchBarClass="h-10 flex-row items-center gap-2 border-b border-line-1 px-[15px]"
        searchClass="flex-1 text-[14px] leading-5 text-fg-1 placeholder:text-fg-4 caret-fg-1"
        listClass="p-[5px]"
        listStyle={props.listHeight !== undefined ? { height: props.listHeight } : { maxHeight: Math.min(props.anchored ? anchoredListHeight : 362, Math.max(0, (props.maxHeight ?? Infinity) - (props.footer || props.action ? 84 : 40))) }}
        itemClass={`px-2.5 disabled:opacity-40 ${corner.box} ${onAction() ? "" : "focus:bg-surface-2"}`}
        groupClass="px-2.5 pt-2.5 pb-1 text-[12px] leading-[18px] text-fg-3"
        searchPrefix={props.searchPrefix ?? <Icon name="search" tone="3" />}
        empty={<View class="items-center py-7">{props.empty}</View>}
        header={props.header}
        renderItem={props.renderItem}
        renderGroup={props.renderGroup}
        onHighlightChange={(event) => props.onHighlightChange?.(event.highlighted)}
        onQueryChange={(event) => props.onQueryChange(event.query)}
        onSelect={(event) => props.onSelect(event.id)}
        onCancel={() => props.onOpenChange(false)}
      />
  );
  const body = (
    <>
      {list}
      <If when={props.footer}>
        {(footer) => <View class="h-10 flex-row items-center gap-2 border-t border-line-1 px-[15px]">{footer()}</View>}
      </If>
      <If when={props.action}>
        {(action) => (
          <View class="border-t border-line-1 p-[5px]">
            <View testID={action().testID} role="button" focusable accessibilityLabel={action().label}
              class={`min-w-0 flex-row items-center gap-2 px-2.5 hover:bg-surface-2 ${control[32].height} ${control[32].corner} ${pressScale} ${focusRing}`}
              onMouseEnter={() => onAction.set(true)} onMouseLeave={() => onAction.set(false)} onPress={action().onPress}>
              <Icon name={action().icon} size={16} tone="3" />
              <Txt grow lines={1} tone="2">{action().label}</Txt>
            </View>
          </View>
        )}
      </If>
    </>
  );
  return (
    <If when={props.anchored} else={
      <BaseDialog
        testID={props.testID}
        open={props.open}
        animation="none"
        accessibilityLabel={props.accessibilityLabel}
        onOpenChange={(event) => props.onOpenChange(event.open)}
        class={`mx-auto mt-[14%] mb-auto w-[520px] max-w-[92%] overflow-hidden ${corner.dock} ${floating} shadow-xl`}
        backdropClass="bg-scrim"
      >
        {body}
        <If when={props.open}><DialogNotices /></If>
      </BaseDialog>
    }>
      <View testID={props.testID}>{body}</View>
    </If>
  );
}
