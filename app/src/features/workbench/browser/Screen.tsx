import { computed, Image, signal, View, type GestureResponderEvent, type Point, type ViewRef, type WheelEvent } from "nsh";
import { t } from "nsh/i18n";
import { copyText } from "../../../shared/feedback";
import { pending } from "../../../lib/timers";
import { watch } from "../../../lib/reactive";
import type { BrowserAction } from "../../../store/browser";
import type { BrowserChoices, BrowserPageView, BrowserPoint } from "../../../store/types";
import { ContextMenu, MenuItem } from "../../../ui/Menu";
import { BrowserKeyboard } from "../../../ui/BrowserControls";
import { Spinner } from "../../../ui/motion";
import { Txt } from "../../../ui/Txt";
import { Pins, SelectionMarks } from "./Annotations";
import { NoteEditor } from "./NoteEditor";
import type { Notes } from "./picking";
import { fit, pagePoint, followSize, modifierMask, type Size, type BrowserFeed } from "./surface";

type Motion = Extract<BrowserAction, { type: "wheel" | "pointer" }>;

function gestures(feed: BrowserFeed, notes: Notes, map: (point: Point) => BrowserPoint) {
  const motion = pending();
  let pendingMove: Extract<Motion, { type: "pointer" }> | undefined;
  let pendingWheel: Extract<Motion, { type: "wheel" }> | undefined;
  let finger: { from: BrowserPoint; last: BrowserPoint; scrolled: boolean } | undefined;
  let keyboard: ViewRef | undefined;
  const picking = notes.picking;
  const editing = () => !!notes.draft().edit;
  const menu = signal<{ choices: BrowserChoices; point: BrowserPoint } | null>(null);
  watch(feed.ready, (ready) => {
    if (ready) return;
    motion.cancel();
    pendingMove = undefined;
    pendingWheel = undefined;
    finger = undefined;
    menu.set(null);
  });
  const send = (action: BrowserAction) => {
    if (!feed.ready() || picking() || editing()) return;
    const target = feed.target();
    const reply = feed.run(action, true);
    if (action.type === "pointer" && action.phase === "down") {
      menu.set(null);
      void reply.then((result) => {
        if (result?.choices && target?.document === feed.page()?.document && target?.generation === feed.page()?.generation && feed.ready()) {
          menu.set({ choices: result.choices, point: action.point });
        }
      });
    }
  };
  const flush = () => {
    motion.cancel();
    if (pendingMove) send(pendingMove);
    if (pendingWheel) send(pendingWheel);
    pendingMove = undefined;
    pendingWheel = undefined;
  };
  const queue = (event: Motion) => {
    if (!feed.ready()) return;
    if (event.type === "wheel") {
      event.dx += pendingWheel?.dx ?? 0;
      event.dy += pendingWheel?.dy ?? 0;
      pendingWheel = event;
    } else pendingMove = event;
    if (!motion.waiting()) motion.frame(flush);
  };
  const wheel = (event: WheelEvent) => {
    const scale = event.deltaMode === "lines" ? 38 : 1;
    queue({ type: "wheel", point: map(event.position), dx: event.delta.x * scale, dy: event.delta.y * scale, modifiers: modifierMask(event.modifiers) });
  };
  const tap = (e: GestureResponderEvent) => map({ x: e.locationX, y: e.locationY });
  const start = (event: GestureResponderEvent) => {
    if (!feed.ready()) return;
    const point = tap(event);
    flush();
    if (picking()) return notes.start(point);
    if (!notes.active()) keyboard?.focus();
    if (event.pointerType === "touch") {
      finger = { from: point, last: point, scrolled: false };
      return;
    }
    send({ type: "pointer", phase: "down", point, button: "left", buttons: 1, count: 1, modifiers: modifierMask(event.modifiers) });
  };
  const move = (event: GestureResponderEvent) => {
    if (!feed.ready()) return;
    const point = tap(event);
    if (picking()) return notes.move(point);
    if (finger) {
      if (Math.hypot(finger.from.x - point.x, finger.from.y - point.y) >= 5) finger.scrolled = true;
      if (finger.scrolled) queue({ type: "wheel", point: finger.from, dx: finger.last.x - point.x, dy: finger.last.y - point.y, modifiers: 0 });
      finger.last = point;
      return;
    }
    queue({ type: "pointer", phase: "move", point, button: "left", buttons: 1, count: 0, modifiers: modifierMask(event.modifiers) });
  };
  const end = (event: GestureResponderEvent, cancelled = false) => {
    const point = tap(event);
    flush();
    if (picking()) return cancelled ? notes.clear() : notes.end(point);
    if (!cancelled && !editing() && !notes.active() && feed.ready()) keyboard?.focus();
    if (finger) {
      const skip = cancelled || finger.scrolled;
      finger = undefined;
      if (skip) return;
      send({ type: "pointer", phase: "down", point, button: "left", buttons: 1, count: 1, modifiers: 0 });
    }
    send({ type: "pointer", phase: "up", point, button: "left", buttons: 0, count: 1, modifiers: modifierMask(event.modifiers) });
  };
  const hover = (position: Point) => {
    if (!feed.ready()) return;
    if (picking()) return notes.move(map(position));
    queue({ type: "pointer", phase: "move", point: map(position), button: "none", buttons: 0, count: 0, modifiers: 0 });
  };
  const copy = (cut: boolean) => {
    if (feed.ready()) void feed.run({ type: "copy", cut }).then((result) => {
      if (result?.clipboard) copyText(result.clipboard);
    });
  };
  return { start, move, end, hover, wheel, copy, send, menu, focus: (ref: ViewRef) => { keyboard = ref; } };
}

export function Screen(props: { feed: BrowserFeed; page: BrowserPageView; notes: Notes; area: () => Size; setArea: (value: Size) => void }) {
  const { feed, notes } = props;
  const picking = notes.picking;
  const keys = () => notes.active() && !notes.draft().edit;
  const box = () => fit(props.area(), props.page, props.page.viewport === "fill" ? 0 : 12);
  const input = gestures(feed, notes, (position) => pagePoint(position, box(), props.page));
  followSize(feed, props.area);
  watch(computed(() => props.page.document), () => notes.clear());
  return (
    <View testID="browser-stage" class="relative min-h-0 min-w-0 flex-1 items-center justify-center overflow-hidden bg-sidebar"
      onLayout={({ bounds }) => props.setArea(bounds.size)}>
      <View class="relative overflow-hidden" testID="browser-surface" accessibilityState={{ busy: !feed.ready() }}
        ref={notes.screen} focusable={keys()} captureKeys={keys() ? ["space", "ArrowUp", "ArrowDown"] : "none"}
        onKeyDown={(event) => notes.key(event, true)} onKeyUp={(event) => notes.key(event, false)}
        onBlur={() => notes.bypass.set(false)}
        classList={{ "cursor-crosshair": picking(), "rounded-(--radius-glyph) shadow-md": props.page.viewport !== "fill" }}
        style={{ width: box().width, height: box().height }}
        onTouchStart={input.start} onTouchMove={input.move} onTouchEnd={(e) => input.end(e)} onTouchCancel={(e) => input.end(e, true)}
        onMouseMove={(event) => { if (!event.pressedButton) input.hover(event.position); }}
        onMouseLeave={notes.leave}
        onWheel={input.wheel}>
        <View class="absolute inset-0" style={{ pointerEvents: "none" }}>
          <If when={feed.frame()}>
            {(src) => <Image testID="browser-frame" src={src()} placeholder={feed.shown()} class="h-full w-full"
              fadeDuration={0} style={{ objectFit: "contain" }} onLoad={feed.loaded} onError={feed.failed} />}
          </If>
          <If when={!feed.shown()}>
            <View class="absolute inset-0 items-center justify-center bg-background"><Spinner /></View>
          </If>
          <If when={props.page.owner === "agent" ? feed.pointer() : undefined}>
            {(pointer) => (
              <View class="absolute flex-row items-center gap-1" style={{
                left: Math.max(0, Math.min(box().width - 62, pointer().x * box().width / props.page.width)),
                top: Math.max(0, Math.min(box().height - 22, pointer().y * box().height / props.page.height)),
              }}>
                <View class="size-2 rounded-full bg-focus" />
                <View class="rounded-(--radius-compact) bg-focus px-2 py-0.5"><Txt size="kbd" tone="on-ink">{t("browser.agentCursor")}</Txt></View>
              </View>
            )}
          </If>
          <SelectionMarks feed={feed} notes={notes} page={props.page} size={box()} />
        </View>
      </View>
      <Pins feed={feed} notes={notes} page={props.page} size={box()} frame={box()} />
      <If when={feed.ready() && !notes.active()}>
        <BrowserKeyboard inputRef={input.focus} copy={input.copy} press={(key, modifiers) => input.send({ type: "press", key, modifiers })} text={(text) => input.send({ type: "text", text })} />
      </If>
      <If when={feed.ready() && !picking() ? input.menu() : null}>
        {(menu) => (
          <ContextMenu open onOpenChange={(open) => { if (!open) input.menu.set(null); }}
            anchorPoint={{ x: box().x + menu().point.x * box().width / props.page.width, y: box().y + menu().point.y * box().height / props.page.height }}>
            <Each of={menu().choices.options} key="index">
              {(option, i) => <MenuItem label={option().label} disabled={option().disabled} checkable checked={option().selected}
                testID={`browser-option-${i()}`} onSelect={() => void feed.run({ type: "choose", index: i(), token: menu().choices.token })} />}
            </Each>
          </ContextMenu>
        )}
      </If>
      <NoteEditor feed={feed} notes={notes} frame={box()} area={props.area()} />
    </View>
  );
}
