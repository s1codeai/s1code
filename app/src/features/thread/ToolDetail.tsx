import { Scroll, View, type JSX, type ScrollEvent, type ScrollRef } from "nsh";
import { t } from "nsh/i18n";
import { pending } from "../../lib/timers";
import { openFileInWorkbench } from "../../shared/panes";
import { CodeBlock } from "../../ui/CodeBlock";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";
import { well } from "../../ui/styles";
import { followsEnd } from "./reading";

const ANSI_PATTERN = /\u001b(?:\[[0-?]*[ -/]*[@-~]|\][^\u0007\u001b]*(?:\u0007|\u001b\\)|[@-Z\\-_])/g;

export function stripAnsi(text: string): string {
  return text.replace(ANSI_PATTERN, "");
}

function parsedJson(text: string): string | undefined {
  const trimmed = text.trim();
  if (!((trimmed.startsWith("{") && trimmed.endsWith("}")) || (trimmed.startsWith("[") && trimmed.endsWith("]")))) return undefined;
  try {
    return JSON.stringify(JSON.parse(trimmed), null, 2);
  } catch {
    return undefined;
  }
}

export function splitStructured(text: string): { prose: string; json?: string } {
  const whole = parsedJson(text);
  if (whole) return { prose: "", json: whole };
  for (const match of text.matchAll(/\n[{[]/g)) {
    const json = parsedJson(text.slice(match.index + 1));
    if (json) return { prose: text.slice(0, match.index).trim(), json };
  }
  return { prose: text.replace(/\n$/, "") };
}

export function StructuredOutput(props: { text: string }) {
  const parts = () => splitStructured(props.text);
  return (
    <>
      <If when={parts().prose.length > 0}><CodeText text={parts().prose} /></If>
      <If when={parts().json}>{(json) => <CodeBlock code={json()} language="json" />}</If>
    </>
  );
}

export function languageOf(path: string): string | undefined {
  const name = path.slice(path.lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  if (dot > 0) return name.slice(dot + 1).toLowerCase();
  return name === "Dockerfile" || name === "Makefile" ? name : undefined;
}

export function ToolDetail(props: { children: JSX.Element; follow: boolean; media?: boolean }) {
  let scroll: ScrollRef | undefined;
  let last: ScrollEvent | undefined;
  let pinned = true;
  let frameHeight = 0;
  const follow = pending();
  return (
    <View class="w-full pb-1.5 pl-8 pt-0.5">
      <Scroll
        testID={props.follow ? "stream-output" : undefined}
        ref={(ref: ScrollRef) => (scroll = ref)}
        smoothWheel
        onScroll={(event) => {
          pinned = followsEnd(last, event, pinned, frameHeight);
          last = event;
        }}
        classList={{ "max-h-[360px]": props.media === true, "max-h-[320px]": !props.media }}
      >
        <View class="gap-2" onLayout={({ bounds }) => {
          if (!props.follow) return;
          follow.frame(() => {
            frameHeight = bounds.size.height;
            if (pinned) scroll?.scrollTo({ y: 1_000_000, animated: false });
          });
        }}>
          {props.children}
        </View>
      </Scroll>
    </View>
  );
}

export function CodeText(props: { text: string }) {
  return <Txt size="code" tone="2">{props.text}</Txt>;
}

export function ShellCommand(props: { command: string }) {
  return (
    <View class="w-full" testID="tool-command">
      <CodeBlock code={props.command.trim()} language="sh" />
    </View>
  );
}

export function FileHeader(props: { path: string; label: string; canOpen: boolean; line?: number; trailer?: string; children?: JSX.Element }) {
  return (
    <View class="min-w-0 flex-row items-center gap-1.5 border-b border-line-1 px-3 py-1.5">
      <Icon name="file" size={14} tone="3" />
      <If when={props.canOpen} else={<Txt size="small" tone="2" lines={1} shrink middle>{props.label}</Txt>}>
        <Pressable
          shape="inline"
          label={t("detail.openFile", { path: props.label })}
          testID="tool-file-open"
          onPress={() => openFileInWorkbench(props.path, props.line)}
        >
          <Txt size="small" tone="2" hoverTone="1" lines={1} shrink middle>{props.label}</Txt>
        </Pressable>
      </If>
      <View class="min-w-0 flex-1" />
      <If when={props.trailer}>{(trailer) => <Txt size="small" tone="4" tabular>{trailer()}</Txt>}</If>
      {props.children}
    </View>
  );
}

export function FileFrame(props: { children: JSX.Element; testID?: string }) {
  return (
    <View testID={props.testID} class={`w-full overflow-hidden ${well}`}>
      {props.children}
    </View>
  );
}

export function CommandOutput(props: { head: string; tail: string; omitted: number }) {
  const head = () => stripAnsi(props.head).replace(/\n$/, "");
  const tail = () => stripAnsi(props.tail).replace(/\n$/, "");
  return (
    <View class="w-full" selectable>
      <If when={head().length > 0}>
        <Txt size="code" tone="3">{head()}</Txt>
      </If>
      <If when={props.omitted > 0}>
        <Txt size="code" tone="4" italic>{t("detail.omitted", { bytes: props.omitted })}</Txt>
      </If>
      <If when={tail().length > 0}>
        <Txt size="code" tone="3">{tail()}</Txt>
      </If>
    </View>
  );
}
