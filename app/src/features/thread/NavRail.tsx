import { signal, View } from "nsh";
import { t } from "nsh/i18n";
import { item } from "../../store/client";
import { HoverCard } from "../../ui/Menu";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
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
  let active = -1;
  for (const [position, { index }] of anchors.entries()) {
    if (index >= firstVisible && index <= lastVisible) return position;
    if (index < firstVisible) active = position;
  }
  return Math.max(active, 0);
}

function plain(text: string, limit: number): string {
  const line =
    text
      .split("\n")
      .map((entry) => entry.replace(/^(#+|>|[-*+]|\d+\.)\s+/, "").replace(/\*\*|__|[`~]/g, "").trim())
      .find((entry) => entry.length > 0) ?? "";
  return line.length > limit ? `${line.slice(0, limit - 1)}…` : line;
}

function Preview(props: { anchor: Anchor }) {
  const user = () => plain(item(props.anchor.itemId)?.text ?? "", 280);
  const reply = () => (props.anchor.replyId ? plain(item(props.anchor.replyId)?.text ?? "", 160) : "");
  return (
    <>
      <Txt size="small" weight="medium" lines={3}>
        {user()}
      </Txt>
      <If when={reply()}>
        {(text) => (
          <Txt size="small" tone="3" lines={3}>
            {text()}
          </Txt>
        )}
      </If>
    </>
  );
}

function Bar(props: { anchor: Anchor; active: boolean; distance: number; onJump: (anchor: Anchor) => void }) {
  const open = signal(false);
  return (
    <HoverCard
      compact
      open={open()}
      onOpenChange={(next) => open.set(next)}
      trigger={
        <Pressable
          testID={`nav-mark-${props.anchor.itemId}`}
          label={t("thread.jumpTo", { text: plain(item(props.anchor.itemId)?.text ?? "", 60) })}
          shape="mark"
          onPress={() => {
            open.set(false);
            props.onJump(props.anchor);
          }}
        >
          <View
            class="h-0.5 w-1.5 rounded-full transition-colors duration-100 group-hover:bg-fg-1"
            classList={{
              "bg-fg-1": props.active,
              "bg-fg-3": !props.active && props.distance === 1,
              "bg-fg-4": !props.active && props.distance > 1,
            }}
          />
        </Pressable>
      }
    >
      <Preview anchor={props.anchor} />
    </HoverCard>
  );
}

export function NavRail(props: { anchors: Anchor[]; active: number; onJump: (anchor: Anchor) => void }) {
  const window = () => {
    const total = props.anchors.length;
    if (total <= maxBars) return { start: 0, list: props.anchors };
    const start = Math.min(Math.max(0, props.active - Math.floor(maxBars / 2)), total - maxBars);
    return { start, list: props.anchors.slice(start, start + maxBars) };
  };
  return (
    <If when={props.anchors.length >= 2}>
      <View testID="nav-rail" class="absolute bottom-0 left-0 top-0 justify-center" style={{ pointerEvents: "box-none" }}>
        <Each of={window().list} key={(anchor) => anchor.itemId}>
          {(anchor) => {
            const position = () => window().start + window().list.indexOf(anchor());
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
