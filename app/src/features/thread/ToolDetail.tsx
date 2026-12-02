import { effect, Scroll, View, type JSX, type ScrollRef } from "nsh";
import { t } from "nsh/i18n";
import { Txt } from "../../ui/Txt";

export function ToolDetail(props: { children: JSX.Element; follow?: string }) {
  let scroll: ScrollRef | undefined;
  effect(() => {
    if (props.follow === undefined) return;
    requestAnimationFrame(() => scroll?.scrollTo({ y: 1_000_000, animated: false }));
  });
  return (
    <View class="w-full pl-[11px] pt-1">
      <View class="border-l-2 border-line-1 pl-[19px]">
        <Scroll ref={(ref: ScrollRef) => (scroll = ref)} class="max-h-[204px]">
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
  return (
    <>
      <If when={props.head.length > 0}>
        <CodeText text={props.head.replace(/\n$/, "")} />
      </If>
      <If when={props.omitted > 0}>
        <Txt size="code" tone="4">{t("detail.omitted", { bytes: props.omitted })}</Txt>
      </If>
      <If when={props.tail.length > 0}>
        <CodeText text={props.tail.replace(/\n$/, "")} />
      </If>
    </>
  );
}
