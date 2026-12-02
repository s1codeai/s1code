import { effect, Scroll, View, type JSX, type ScrollRef } from "nsh";
import { t } from "nsh/i18n";
import { Frame } from "../../ui/Frame";
import { Txt } from "../../ui/Txt";

export function DetailBox(props: { children: JSX.Element; follow?: string; flush?: boolean; testID?: string }) {
  let scroll: ScrollRef | undefined;
  effect(() => {
    if (props.follow === undefined) return;
    requestAnimationFrame(() => scroll?.scrollTo({ y: 1_000_000, animated: false }));
  });
  return (
    <View class="w-full pl-[11px] pt-[3px] pb-[7px]">
      <Frame kind="detail" testID={props.testID}>
        <Scroll ref={(ref: ScrollRef) => (scroll = ref)} class="max-h-[204px]" contentClass={props.flush ? "py-0" : "pl-5 pr-3 py-2"}>
          {props.children}
        </Scroll>
      </Frame>
    </View>
  );
}

export function CodeText(props: { text: string; tone?: "1" | "2" | "3" | "4" }) {
  return (
    <Txt size="code" tone={props.tone ?? "3"}>
      {props.text}
    </Txt>
  );
}

export function CommandOutput(props: { command: string; head: string; tail: string; omitted: number }) {
  return (
    <View class="gap-0">
      <View class="flex-row gap-[7px]">
        <Txt size="code" tone="4">
          {t("detail.prompt")}
        </Txt>
        <Txt size="code" tone="1" shrink>
          {props.command}
        </Txt>
      </View>
      <If when={props.head.length > 0}>
        <CodeText text={props.head.replace(/\n$/, "")} />
      </If>
      <If when={props.omitted > 0}>
        <Txt size="code" tone="4">
          {t("detail.omitted", { bytes: props.omitted })}
        </Txt>
      </If>
      <If when={props.tail.length > 0}>
        <CodeText text={props.tail.replace(/\n$/, "")} />
      </If>
    </View>
  );
}

export function Note(props: { children: JSX.Element }) {
  return (
    <View class="w-full pl-[11px] pt-[3px] pb-[7px]">
      <View class="border-l-2 border-line-2 pl-[19px]">{props.children}</View>
    </View>
  );
}
