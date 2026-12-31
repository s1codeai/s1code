import { context, Scroll, View, type JSX, type ScrollRef } from "nsh";
import { t } from "nsh/i18n";
import { shortcuts } from "../../shared/shortcuts";
import { ControlRow } from "../../ui/ControlRow";
import { Kbd } from "../../ui/Kbd";
import { isNarrow } from "../../ui/layout";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { scrollbarTheme } from "../../ui/scrollbar";

const wideDetail = 880;
const readingWidth = 760;
const asideWidth = 288;
const gutter = 16;
const barPadding = 8;
const tightBar = 480;
const fullBar = 680;
const leadWidth = 88;
export const chatRoom = 64;
export const roomFor = (width: number, led = false) => {
  const bar = width - (led ? leadWidth : 0);
  return { wide: width >= wideDetail, tight: width > 0 && bar < tightBar, full: bar >= fullBar };
};

const foldedShare = 0.6;
const shortestPage = 320;
export function foldFor(height: number) {
  const page = Math.max(shortestPage, height || Infinity);
  return { limit: Math.round(page * foldedShare), slack: Math.round(page * (1 - foldedShare)) };
}

function readingInset(width: number) {
  const aside = roomFor(width).wide ? asideWidth : 0;
  return Math.max(gutter, (width - Math.min(readingWidth + aside, width - gutter * 2)) / 2);
}

export const DetailChrome = context<{ bar: (content: JSX.Element) => JSX.Element; led: boolean; hideList?: () => void } | null>(null);

export function DetailBar(props: { joined?: boolean; title?: JSX.Element; width?: number; children: JSX.Element }) {
  const chrome = DetailChrome();
  const inset = () => (chrome?.led ? gutter : readingInset(props.width ?? 0)) - barPadding;
  const content = () => <>
    <If when={props.title}><View class="min-w-0 flex-1 flex-row items-center gap-2" style={{ paddingLeft: inset() }}>{props.title}</View></If>
    {props.children}
  </>;
  return <View class="relative shrink-0">
    <If when={chrome} else={
      <View class="pl-2 pr-2.5" classList={{ "h-10": !isNarrow(), "h-11": isNarrow() }}><ControlRow height={24} class="h-full">{content()}</ControlRow></View>
    }>
      {(own) => own().bar(content())}
    </If>
    <If when={!props.joined}><View class="pointer-events-none absolute inset-x-0 bottom-0 h-px bg-line-1" /></If>
  </View>;
}

export function HideListItem() {
  const chrome = DetailChrome();
  return <If when={chrome?.hideList}>
    {(hide) => <>
      <MenuSeparator />
      <MenuItem label={t("review.hideList")} testID="review-hide-list" trailing={<Kbd keys={shortcuts.maximize} />} onSelect={() => hide()()} />
    </>}
  </If>;
}

export function DetailScroll(props: {
  testID: string; wide: boolean; scrollRef?: (scroller: ScrollRef) => void; onScroll?: (y: number) => void;
  header: JSX.Element; card: () => JSX.Element; children: JSX.Element;
}) {
  return <Scroll scrollbar={scrollbarTheme} smoothWheel ref={(next) => props.scrollRef?.(next)} onScroll={({ offset }) => props.onScroll?.(offset.y)}
    class="min-h-0 flex-1" testID={props.testID} contentStyle={{ paddingBottom: chatRoom, paddingHorizontal: gutter, paddingTop: 8 }}>
    <View class="w-full flex-row justify-center gap-8">
      <View class="min-w-0 flex-1 gap-4" style={{ maxWidth: readingWidth }}>
        {props.header}
        <If when={!props.wide}>{props.card()}</If>
        <View class="gap-4 pt-1">{props.children}</View>
      </View>
      <If when={props.wide}><View class="w-64 shrink-0">{props.card()}</View></If>
    </View>
  </Scroll>;
}
