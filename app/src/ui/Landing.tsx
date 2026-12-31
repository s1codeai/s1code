import { computed, createMotion, Image, signal, View, windowSize, type Easing, type JSX, type MotionSpec, type ViewRef } from "nsh";
import { Button as BaseButton } from "nsh/base";
import one from "../../assets/logo/mark-one.svg";
import letter from "../../assets/logo/mark-s.svg";
import { clamp } from "../lib/collections";
import { watch } from "../lib/reactive";
import { AgentMark } from "./AgentLogo";
import { Checkbox } from "./Checkbox";
import { corner } from "./control";
import { glide, Spinner, Swap } from "./motion";
import { Pressable } from "./Pressable";
import { sentenceSize } from "./Sentence";
import { focusRing, pressScale } from "./styles";
import { titleBarHeight } from "./TitleBar";
import { Txt } from "./Txt";

const SOFT: Easing = [0.22, 1, 0.36, 1];
const MARK = 96;
const VIEW = 314;
const STEM = { x: 248, width: 66 };
export const INTRO_MS = 1180;
const LETTER_LEAVES = 540;
const FOOT = 60;
const EDGE = 12;

export type LandingColumn = { width: number; left: number; top: number; paper: number; full: number; narrow: boolean; middle: number; font: number };

export function landingColumn(): LandingColumn {
  const { width, height } = windowSize();
  const font = sentenceSize();
  const line = Math.round(font * 1.3);
  const narrow = width <= 800;
  const column = Math.min(880, width - 2 * clamp(width * 0.08, 40, 124));
  const middle = Math.round(height * 0.46);
  return {
    width: column,
    left: Math.round((width - column) / 2),
    top: Math.round(middle - (3 * line + (narrow ? 100 : 72)) / 2),
    paper: Math.max(2 * line, line + 56),
    full: Math.max(3 * line, line + 88),
    narrow,
    middle,
    font,
  };
}

const PANEL = { most: 280, least: 120 };

export function landingRoom(): number {
  const { full } = landingColumn();
  return clamp(windowSize().height - titleBarHeight() - full - 150 - EDGE, PANEL.least, PANEL.most);
}

export function LandingPage(props: {
  testID?: string;
  chrome?: JSX.Element;
  sentence: JSX.Element;
  tray?: JSX.Element;
  acts: JSX.Element;
  links?: JSX.Element;
  note?: JSX.Element;
  extra?: JSX.Element;
  foot?: JSX.Element;
  joined: boolean;
  keyed: boolean;
  hushed: boolean;
  veiled: boolean;
  children?: JSX.Element;
}) {
  const column = landingColumn;
  const tall = signal(0);
  const room = () => windowSize().height - FOOT - tall();
  const footed = computed(() => room() >= Math.min(column().top, titleBarHeight() + 16));
  const top = computed(() => {
    const natural = column().top;
    if (footed()) return Math.min(natural, room());
    return Math.max(titleBarHeight(), Math.min(natural, windowSize().height - EDGE - tall()));
  });
  const stacked = () => column().narrow && (props.keyed || column().width < 330);
  const lift = glide(top, () => `${windowSize().width}:${windowSize().height}`, 200);
  return (
    <View testID={props.testID} class="absolute inset-0 bg-background">
      {props.chrome}
      <View ref={lift} class="absolute" style={{ left: column().left, top: top(), width: column().width }} onLayout={({ bounds }) => tall.set(bounds.size.height)}>
        <View style={{ minHeight: column().paper }}>
          {props.sentence}
          {props.tray}
        </View>
        <View
          class="mt-[26px] flex-row items-center transition-opacity duration-150"
          classList={{
            "min-h-[46px]": !column().narrow,
            "flex-wrap content-start": column().narrow,
            "min-h-[74px]": stacked(),
            "opacity-0 pointer-events-none": props.hushed,
          }}
          accessibilityElementsHidden={props.hushed}
        >
          {props.acts}
          <View class="flex-row items-center gap-1" classList={{ "ml-3.5": !stacked(), "flex-wrap": column().narrow, "-ml-3 min-h-7 w-full": stacked() }}>
            {props.links}
          </View>
        </View>
        <View
          class="mt-2.5 max-w-[620px] transition-opacity duration-300"
          classList={{ "h-10": !props.joined && !column().narrow, "h-[60px]": !props.joined && column().narrow, "opacity-0": props.hushed }}
        >
          {props.note}
        </View>
        <View class="transition-opacity duration-300" classList={{ "opacity-0 pointer-events-none": props.hushed }}>{props.extra}</View>
      </View>
      <View
        class="absolute inset-x-0 bottom-0 items-center transition-opacity duration-500"
        classList={{ "opacity-0 pointer-events-none": props.veiled || !footed() }}
        style={{ height: FOOT }}
        accessibilityElementsHidden={!footed()}
      >
        <View class="h-full flex-row items-center gap-1.5" style={{ width: column().width }}>{props.foot}</View>
      </View>
      {props.children}
    </View>
  );
}

export function LandingNote(props: { id: string; head?: string; text: string; busy?: boolean; failed?: boolean; testID?: string }) {
  return (
    <Swap value={props.id} class="flex-row items-start gap-[7px]">
      <If when={props.busy}>
        <View class="h-5 shrink-0 items-center justify-center"><Spinner /></View>
      </If>
      <Txt testID={props.testID} tone={props.failed ? "destructive" : "3"} lines={landingColumn().narrow ? 3 : 2} shrink>
        <If when={props.head}>{(head) => <Txt inFlow weight="medium">{`${head()}\u2002 `}</Txt>}</If>
        {props.text}
      </Txt>
    </Swap>
  );
}

export function LandingRise(props: { delay?: number; lift?: number; class?: string; children: JSX.Element }) {
  const enter: MotionSpec = {
    duration: 240,
    delay: props.delay ?? 0,
    easing: SOFT,
    keyframes: { opacity: [0, 1], translateY: [props.lift ?? 0, 0] },
  };
  const motion = createMotion({ enter });
  return <View class={props.class} style={motion.style}>{props.children}</View>;
}

export function AccountPill(props: { kind: string; title: string; detail: string; testID?: string; buttonRef?: (view: ViewRef) => void; onPress: () => void }) {
  return (
    <BaseButton
      testID={props.testID}
      ref={props.buttonRef}
      accessibilityLabel={props.title}
      accessibilityDescription={props.detail}
      onPress={props.onPress}
      class={`h-[46px] shrink-0 flex-row items-center gap-[9px] border border-dashed border-ink/30 pl-[11px] pr-[15px] hover:border-solid hover:border-ink/50 hover:bg-raised ${corner.dock} ${focusRing} ${pressScale}`}
    >
      <AgentMark kind={props.kind} size={22} />
      <View>
        <Txt weight="semibold" lines={1}>{props.title}</Txt>
        <Txt size="kbd" tone="3" lines={1}>{props.detail}</Txt>
      </View>
    </BaseButton>
  );
}

export function TrayQuestion(props: { text: string }) {
  return <View class="mb-2"><Txt size="title" weight="medium">{props.text}</Txt></View>;
}

export function LandingMark(props: { column: LandingColumn; leaving: boolean; arrived: boolean }) {
  const letterMotion = createMotion();
  const oneMotion = createMotion();
  const whole = createMotion(props.arrived ? {} : { enter: { duration: 380, delay: 60, easing: SOFT, keyframes: { opacity: [0, 1], scale: [0.9, 1] } } });
  const pen = createMotion({ initial: { opacity: 0 } });
  const scale = MARK / VIEW;
  const geometry = () => {
    const { column } = props;
    const caret = { width: Math.max(2, Math.round(column.font * 0.065)), height: Math.round(column.font * 1.02) };
    const caretX = column.left + caret.width / 2;
    const caretY = column.top + Math.round(column.font * 0.14) + caret.height / 2;
    const page = windowSize().width;
    const stemWidth = STEM.width * scale;
    const stemX = page / 2 - MARK / 2 + STEM.x * scale + stemWidth / 2;
    return { caret, dx: stemX - caretX, dy: column.middle - caretY, sx: stemWidth / caret.width, sy: MARK / caret.height };
  };
  let played = false;
  const play = () => {
    if (played) return;
    played = true;
    const from = geometry();
    const start = { translateX: from.dx, translateY: from.dy, scaleX: from.sx, scaleY: from.sy };
    const end = { translateX: 0, translateY: 0, scaleX: 1, scaleY: 1 };
    const span = INTRO_MS - LETTER_LEAVES;
    void letterMotion.play({ duration: 300, easing: "easeIn", keyframes: { opacity: [1, 0], translateX: [0, -12] } });
    void oneMotion.play({ duration: 150, delay: 70, easing: "linear", keyframes: { opacity: [1, 0] } });
    void pen.play({
      duration: span,
      keyframes: [
        { ...start, opacity: 0, offset: 0 },
        { ...start, opacity: 1, offset: 0.09 },
        { ...start, opacity: 1, offset: 0.2, easing: [0.62, 0, 0.16, 1] as Easing },
        { ...end, opacity: 1, offset: 0.94 },
        { ...end, opacity: 1, offset: 1 },
      ],
    });
  };
  watch(() => props.leaving, (leaving) => {
    if (leaving) play();
  });
  return (
    <View class="pointer-events-none absolute inset-0" accessibilityElementsHidden>
      <View class="absolute" style={{ left: Math.round(windowSize().width / 2 - MARK / 2), top: props.column.middle - MARK / 2, width: MARK, height: MARK }}>
        <View class="relative size-full" style={whole.style}>
          <View class="absolute inset-0" style={letterMotion.style}><Image src={letter} class="size-full tint-fg-1" /></View>
          <View class="absolute inset-0" style={oneMotion.style}><Image src={one} class="size-full tint-fg-1" /></View>
        </View>
      </View>
      <View
        class={`absolute bg-fg-1 ${corner.cell}`}
        style={{
          left: props.column.left,
          top: props.column.top + Math.round(props.column.font * 0.14),
          width: geometry().caret.width,
          height: geometry().caret.height,
          ...pen.style,
        }}
      />
    </View>
  );
}

export function LandingPeek(props: { id: string; onPeek: (id: string | null) => void; children: JSX.Element }) {
  return (
    <View
      class="shrink-0"
      onMouseEnter={() => props.onPeek(props.id)}
      onMouseLeave={() => props.onPeek(null)}
      onFocusIn={() => props.onPeek(props.id)}
      onFocusOut={() => props.onPeek(null)}
    >
      {props.children}
    </View>
  );
}

export function LandingCode(props: { text: string; testID?: string; children?: JSX.Element }) {
  return (
    <View testID={props.testID} class={`mt-3 max-w-full flex-row items-center gap-1.5 self-start bg-surface-2 py-1 pl-2.5 pr-1 ${corner.row}`}>
      <Txt size="code" tone="2" lines={1} shrink>{props.text}</Txt>
      {props.children}
    </View>
  );
}

export function PopRow(props: {
  leading?: JSX.Element;
  title: string;
  detail?: string;
  failed?: boolean;
  quiet?: boolean;
  wrap?: boolean;
  trailing?: JSX.Element;
  selected?: boolean;
  testID?: string;
  onPress?: () => void;
}) {
  const body = () => (
    <View class="min-h-11 w-full flex-row items-center gap-2.5 px-2.5 py-[5px]">
      {props.leading}
      <View class="min-w-0 flex-1">
        <Txt weight="medium" lines={1} tone={props.quiet ? "3" : "1"}>{props.title}</Txt>
        <If when={props.detail}>
          {(detail) => <Txt size="small" tone={props.failed ? "destructive" : "3"} lines={props.wrap ? 2 : 1}>{detail()}</Txt>}
        </If>
      </View>
      {props.trailing}
    </View>
  );
  return (
    <If when={props.onPress} else={<View testID={props.testID} class="w-full">{body()}</View>}>
      {(press) => (
        <Pressable shape="choice" label={props.title} description={props.detail} selected={props.selected} testID={props.testID} onPress={() => press()()}>
          {body()}
        </Pressable>
      )}
    </If>
  );
}

export function PopLine(props: { leading?: JSX.Element; label: string; trailing?: JSX.Element; selected?: boolean; quiet?: boolean; testID?: string; onPress: () => void }) {
  return (
    <Pressable shape="choice" label={props.label} selected={props.selected} testID={props.testID} onPress={props.onPress}>
      <View class="h-[34px] w-full flex-row items-center gap-2.5 px-2.5">
        {props.leading}
        <View class="min-w-0 flex-1"><Txt lines={1} tone={props.quiet ? "2" : "1"}>{props.label}</Txt></View>
        {props.trailing}
      </View>
    </Pressable>
  );
}

export function PopCheckRow(props: { checked: boolean; title: string; detail?: string; count?: string; marks?: JSX.Element; testID?: string; onPress: () => void }) {
  return (
    <Checkbox row label={props.title} description={props.detail} checked={props.checked} testID={props.testID} onChange={props.onPress}>
      <Txt lines={1} shrink tone={props.checked ? "1" : "2"}>{props.title}</Txt>
      <View class="min-w-0 flex-1"><Txt size="small" tone="4" lines={1} middle>{props.detail}</Txt></View>
      <If when={props.count}>{(count) => <Txt size="small" tone="3" tabular>{count()}</Txt>}</If>
      {props.marks}
    </Checkbox>
  );
}

export function PopHint(props: { text: string; testID?: string }) {
  return <View class="px-3 pb-1 pt-1.5"><Txt size="small" tone="4" testID={props.testID}>{props.text}</Txt></View>;
}

export function PopRule() {
  return <View class="mx-2.5 my-1 h-px bg-line-1" />;
}

export function PopBody(props: { testID?: string; children: JSX.Element }) {
  return <View testID={props.testID} class="p-1.5">{props.children}</View>;
}
