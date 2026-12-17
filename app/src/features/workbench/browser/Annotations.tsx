import { View } from "nsh";
import { t } from "nsh/i18n";
import { clamp } from "../../../lib/collections";
import type { BrowserHit, BrowserPageView, BrowserRect } from "../../../store/types";
import { AnnotationPin, pickAccent } from "../../../ui/Annotation";
import { Pressable } from "../../../ui/Pressable";
import { Tip } from "../../../ui/Tip";
import { Txt } from "../../../ui/Txt";
import { nextTint, tagName, type Notes } from "./picking";
import { displayRect, relativeMark, type BrowserFeed, type Size } from "./surface";

type MarkProps = { feed: BrowserFeed; page: BrowserPageView; size: Size; notes: Notes };
type Box = ReturnType<typeof displayRect>;

function description(hit: BrowserHit | undefined, rect: BrowserRect) {
  if (!hit || hit.tag === "region") {
    return t("browser.measure", { tag: t("browser.region"), width: String(Math.round(rect.width)), height: String(Math.round(rect.height)) });
  }
  const selector = hit.selector.startsWith(hit.tag) ? hit.selector.slice(hit.tag.length) : hit.selector;
  return [tagName(hit), selector].filter(Boolean).join(" ");
}

function Label(props: { box: Box; size: Size; tint: number; text: string }) {
  const top = () => {
    const { top, height } = props.box;
    if (top >= 23) return top - 22;
    return top + height + 22 < props.size.height ? top + height + 2 : 3;
  };
  const right = () => clamp(props.size.width - props.box.left - props.box.width, 3, Math.max(3, props.size.width - 143));
  return (
    <View class={`absolute h-5 max-w-[212px] flex-row items-center rounded-(--radius-compact) px-2 shadow-sm ${pickAccent(props.tint).label}`}
      testID="browser-selection-label" style={{ top: top(), right: right() }}>
      <Txt size="kbd" tone="on-material" weight="semibold" lines={1} shrink>{props.text}</Txt>
    </View>
  );
}

export function SelectionMarks(props: MarkProps) {
  const { notes, feed } = props;
  const marks = () => notes.draft().edit?.marks ?? [];
  const position = (r: BrowserRect) => displayRect(r, props.size, props.page);
  const hover = () => notes.hover();
  const next = () => notes.box() ?? hover()?.rect;
  const tint = () => marks().find((mark) => mark.hit.context === hover()?.context)?.tint ?? nextTint(marks());
  return (
    <If when={notes.picking()}>
      <View class="absolute inset-0 pointer-events-none">
        <Each of={marks()} key={(mark) => mark.id}>
          {(mark, i) => (
            <If when={relativeMark(mark(), props.page, feed.scroll())}>
              {(rect) => (
                <>
                  <View testID={`browser-selected-${mark().id}`} class={`absolute border-2 ${pickAccent(mark().tint).edge}`}
                    style={position(rect())} />
                  <If when={!next() && i() === marks().length - 1}>
                    <Label size={props.size} tint={mark().tint} box={position(rect())} text={description(mark().hit, rect())} />
                  </If>
                </>
              )}
            </If>
          )}
        </Each>
        <If when={next()}>
          {(rect) => (
            <>
              <View class={`absolute border-2 ${pickAccent(tint()).edge}`} style={position(rect())} testID="browser-selection" />
              <Label size={props.size} tint={tint()} box={position(rect())} text={description(notes.box() ? undefined : hover(), rect())} />
            </>
          )}
        </If>
      </View>
    </If>
  );
}

export function Pins(props: MarkProps & { frame: BrowserRect }) {
  const { feed, notes } = props;
  const editing = () => !!notes.draft().edit;
  return (
    <If when={notes.picking() && notes.draft().pending.length > 0}>
      <View class="absolute overflow-hidden" style={{ left: props.frame.x, top: props.frame.y, width: props.frame.width,
        height: props.frame.height, pointerEvents: "box-none" }}>
        <Each of={notes.draft().pending} key="index">
          {(note, i) => (
            <Each of={note().marks} key={(mark) => mark.id}>
              {(mark, j) => (
                <If when={notes.draft().edit?.index !== i() ? relativeMark(mark(), props.page, feed.scroll()) : null}>
                  {(r) => (
                    <View class="absolute" style={{
                      left: clamp(r().point.x * props.size.width / props.page.width - 3, 2, props.size.width - 30),
                      top: clamp(r().point.y * props.size.height / props.page.height - 24, 2, props.size.height - 28),
                      pointerEvents: editing() ? "none" : "auto",
                    }}>
                      <Pressable shape="inline" label={t("browser.editing", { number: String(i() + 1) })}
                        testID={j() === 0 ? `browser-pin-${i() + 1}` : `browser-pin-${i() + 1}-${j() + 1}`}
                        tooltip={<Tip label={note().text} />} onPress={() => notes.revise(i())}
                        onHoverChange={(on) => notes.highlighted.set(on ? i() : undefined)}>
                        <AnnotationPin number={i() + 1} highlighted={notes.highlighted() === i()} />
                      </Pressable>
                    </View>
                  )}
                </If>
              )}
            </Each>
          )}
        </Each>
      </View>
    </If>
  );
}
