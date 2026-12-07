import { effect, Scroll, View, type JSX, type ScrollRef } from "nsh";
import { t } from "nsh/i18n";
import { nextFrame } from "../../lib/timers";
import { Txt } from "../../ui/Txt";

const ANSI_PATTERN = /\u001b(?:\[[0-?]*[ -/]*[@-~]|\][^\u0007\u001b]*(?:\u0007|\u001b\\)|[@-Z\\-_])/g;

export function stripAnsi(text: string): string {
  return text.replace(ANSI_PATTERN, "");
}

export function prettyStructured(text: string): string {
  const trimmed = text.trim();
  if (!trimmed) return "";
  if ((trimmed.startsWith("{") && trimmed.endsWith("}")) || (trimmed.startsWith("[") && trimmed.endsWith("]"))) {
    try {
      return JSON.stringify(JSON.parse(trimmed), null, 2);
    } catch {
      return text;
    }
  }
  return text;
}

export function ToolDetail(props: { children: JSX.Element; follow?: string; media?: boolean }) {
  let scroll: ScrollRef | undefined;
  effect(() => {
    if (props.follow === undefined) return;
    nextFrame(() => scroll?.scrollTo({ y: 1_000_000, animated: false }));
  });
  return (
    <View class="w-full pl-[11px] pt-1">
      <View class="border-l-2 border-line-1 pl-[19px]">
        <Scroll ref={(ref: ScrollRef) => (scroll = ref)} classList={{ "max-h-[288px]": props.media === true, "max-h-[204px]": !props.media }}>
          {props.children}
        </Scroll>
      </View>
    </View>
  );
}

export function CodeText(props: { text: string }) {
  return <Txt size="code" tone="2">{props.text}</Txt>;
}

export function CommandOutput(props: { head: string; tail: string; omitted: number }) {
  const head = () => stripAnsi(props.head).replace(/\n$/, "");
  const tail = () => stripAnsi(props.tail).replace(/\n$/, "");
  return (
    <>
      <If when={head().length > 0}>
        <CodeText text={head()} />
      </If>
      <If when={props.omitted > 0}>
        <Txt size="code" tone="4">{t("detail.omitted", { bytes: props.omitted })}</Txt>
      </If>
      <If when={tail().length > 0}>
        <CodeText text={tail()} />
      </If>
    </>
  );
}
