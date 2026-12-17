import { computed, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { item } from "../../store/selection";
import { plainContextText } from "../../store/threads";
import { readingRail } from "../../ui/layout";
import { HintText, HoverCardTip } from "../../ui/Tip";
import { NavTick } from "./NavTick";
import { Pressable } from "../../ui/Pressable";
import { plainMarkdown } from "./preview";
import type { Row } from "./rows";

export type Anchor = { index: number; itemId: string; replyId: string | null };

const maxBars = 28;

export function anchorsOf(rows: Row[]): Anchor[] {
  const anchors: Anchor[] = [];
  rows.forEach((row, index) => {
    const last = anchors.at(-1);
    if (row.kind === "bubble") {
      anchors.push({ index, itemId: row.itemId, replyId: null });
    } else if (row.kind === "text" && last) {
      last.replyId = row.itemId;
    }
  });
  return anchors;
}

export function activeAnchor(anchors: Anchor[], firstVisible: number, lastVisible: number): number {
  let start = 0;
  let end = anchors.length;
  while (start < end) {
    const middle = Math.floor((start + end) / 2);
    const anchor = anchors[middle];
    if (anchor && anchor.index < firstVisible) start = middle + 1;
    else end = middle;
  }
  const next = anchors[start];
  return next && next.index <= lastVisible ? start : Math.max(0, start - 1);
}

function plain(text: string, limit: number): string {
  for (const line of text.split("\n")) {
    const value = plainMarkdown(line);
    if (!value) continue;
    const characters = Array.from(value);
    return characters.length > limit ? `${characters.slice(0, limit - 1).join("")}…` : value;
  }
  return "";
}

function Bar(props: { anchor: Anchor; active: boolean; distance: number; onJump: (anchor: Anchor) => void }) {
  const open = signal(false);
  const user = computed(() => plainContextText(item(props.anchor.itemId)?.text ?? ""));
  const reply = () => props.anchor.replyId ? plain(item(props.anchor.replyId)?.text ?? "", 120) : "";
  return (
    <Pressable
      testID={`nav-mark-${props.anchor.itemId}`}
      label={t("thread.jumpTo", { text: plain(user(), 60) })}
      shape="mark"
      tooltip={<HoverCardTip compact testID="nav-preview" open={open()} onOpenChange={(next) => open.set(next)}
        content={() => <HintText small label={plain(user(), 120)} detail={reply()} />} />}
      onPress={() => {
        open.set(false);
        props.onJump(props.anchor);
      }}
    >
      <NavTick active={props.active} near={props.distance === 1} />
    </Pressable>
  );
}

export function NavRail(props: { anchors: Anchor[]; active: number; onJump: (anchor: Anchor) => void }) {
  const start = computed(() => Math.max(0, Math.min(props.active - Math.floor(maxBars / 2), props.anchors.length - maxBars)));
  const visible = computed(() => props.anchors.length <= maxBars ? props.anchors : props.anchors.slice(start(), start() + maxBars));
  return (
    <If when={props.anchors.length >= 2}>
      <View testID="nav-rail" class={`absolute bottom-0 left-2 top-0 justify-center ${readingRail}`} style={{ pointerEvents: "box-none" }}>
        <Each of={visible()} key={(anchor) => anchor.itemId}>
          {(anchor, index) => {
            const position = () => start() + index();
            return (
              <Bar
                anchor={anchor()}
                active={position() === props.active}
                distance={Math.abs(position() - props.active)}
                onJump={props.onJump}
              />
            );
          }}
        </Each>
      </View>
    </If>
  );
}
