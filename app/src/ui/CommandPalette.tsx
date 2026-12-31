import { computed, Scroll, signal, View, type JSX } from "nsh";
import { Button as BaseButton, Command, Dialog as BaseDialog, type CommandEntry, type CommandGroup, type CommandItem } from "nsh/base";
import { sustained } from "../lib/reactive";
import { control, corner } from "./control";
import { Icon } from "./Icon";
import type { IconName } from "./icons";
import { rowGap } from "./menuLevel";
import { Spinner } from "./motion";
import { scrollbarTheme } from "./scrollbar";
import { SkeletonRows } from "./Skeleton";
import { floating, focusRing, pressScale } from "./styles";
import { Tip } from "./Tip";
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
  skeleton?: boolean;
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

const ROW = 32;
const PITCH = ROW + rowGap;
const SHOWN_ROWS = 4;
const LIST_PADDING = 4;
const REFRESH_SHOWN_AFTER = 300;
const cutThroughRow = (room: number) => Math.max(1, Math.floor((room - LIST_PADDING) / PITCH - 0.5) + 0.5) * PITCH + LIST_PADDING;
const visibleRows = (count: number) => Math.min(count, SHOWN_ROWS + 0.5) * PITCH;
export const paletteSectionHeight = (rows: number, fixed: number) => visibleRows(rows) + fixed * PITCH + 35;

export function PaletteRow(props: { testID: string; label: string; checked?: boolean; disabled?: boolean; tip?: string; onPress: () => void; children: JSX.Element }) {
  return (
    <BaseButton testID={props.testID} role={props.checked === undefined ? "button" : "radio"} accessibilityLabel={props.label}
      accessibilityState={{ checked: props.checked }} disabled={props.disabled}
      tooltip={props.tip ? <Tip label={props.tip} placement="right" /> : undefined} onPress={props.onPress}
      class={`my-px w-full min-w-0 px-2.5 hover:bg-surface-2 disabled:opacity-40 ${control[ROW].height} ${control[ROW].corner} ${pressScale} ${focusRing}`}>
      {props.children}
    </BaseButton>
  );
}

export function PaletteSection(props: { title: string; testID: string; rows: number; children: JSX.Element; fixed?: JSX.Element }) {
  return (
    <View class="border-t border-line-1 px-[5px] pb-1 pt-[5px]" role="radiogroup" accessibilityLabel={props.title} testID={props.testID}>
      <View class="h-6 justify-center px-2.5"><Txt size="small" tone="3" lines={1}>{props.title}</Txt></View>
      <Scroll scrollbar={scrollbarTheme} style={{ height: visibleRows(props.rows) }}>{props.children}</Scroll>
      {props.fixed}
    </View>
  );
}

export function CommandPalette(props: CommandPaletteProps) {
  const onAction = signal(false);
  const refreshing = sustained(() => props.loading === true && props.items.length > 0, REFRESH_SHOWN_AFTER);
  const skeleton = computed(() => props.skeleton === true);
  const roomForList = () => {
    const usual = props.anchored ? anchoredListHeight : 362;
    const room = Math.max(0, (props.maxHeight ?? Infinity) - (props.footer || props.action ? 84 : 40));
    return room < usual && props.items.length * PITCH + 2 * LIST_PADDING > room ? cutThroughRow(room) : Math.min(usual, room);
  };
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
        listClass={props.items.length > 0 ? "px-[5px] py-1" : ""}
        listStyle={props.listHeight !== undefined ? { height: props.listHeight } : { maxHeight: roomForList() }}
        itemClass={`my-px px-2.5 disabled:opacity-40 ${corner.box} ${onAction() ? "" : "focus:bg-surface-2"}`}
        groupClass="px-2.5 pt-2.5 pb-1 text-[12px] leading-[18px] text-fg-3"
        searchPrefix={props.searchPrefix ?? <Icon name="search" tone="3" />}
        searchSuffix={skeleton() ? (
          <If when={refreshing()}><Spinner testID="palette-loading" /></If>
        ) : undefined}
        empty={<View class="items-center py-7">{props.empty}</View>}
        footer={<If when={props.skeleton && props.loading && props.items.length === 0}><SkeletonRows testID="palette-skeleton" count={SHOWN_ROWS} /></If>}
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
          <View class="border-t border-line-1 px-[5px] py-1">
            <View onMouseEnter={() => onAction.set(true)} onMouseLeave={() => onAction.set(false)}>
              <PaletteRow testID={action().testID} label={action().label} onPress={action().onPress}>
                <View class="h-full min-w-0 flex-row items-center gap-2">
                  <Icon name={action().icon} size={16} tone="3" />
                  <Txt grow lines={1} tone="2">{action().label}</Txt>
                </View>
              </PaletteRow>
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
