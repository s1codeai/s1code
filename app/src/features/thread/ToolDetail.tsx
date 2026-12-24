import { computed, Scroll, signal, View, type JSX, type ScrollEvent, type ScrollRef } from "nsh";
import { t } from "nsh/i18n";
import { pending } from "../../lib/timers";
import { corner } from "../../ui/control";
import { openFile } from "./openFile";
import { ThreadScopeContext } from "./scope";
import { CodeBlock } from "../../ui/CodeBlock";
import { Icon } from "../../ui/Icon";
import { Pressable } from "../../ui/Pressable";
import { ResultActions, ResultContext, type ResultFormat } from "../../ui/Result";
import { Txt } from "../../ui/Txt";
import { well } from "../../ui/styles";
import { outputFloor } from "./reading";
import { scrollbarTheme } from "../../ui/scrollbar";

const ANSI_PATTERN = /\u001b(?:\[[0-?]*[ -/]*[@-~]|\][^\u0007\u001b]*(?:\u0007|\u001b\\)|[@-Z\\-_])/g;

export function stripAnsi(text: string, separateCursorMoves = false): string {
  if (!text.includes("\u001b")) return text;
  if (!separateCursorMoves) return text.replace(ANSI_PATTERN, "");
  return text.replace(ANSI_PATTERN, (sequence) =>
    sequence.startsWith("\u001b[") && /[A-HJKSTdf]$/.test(sequence) ? " " : "");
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
  const trimmed = text.trimEnd();
  if (trimmed.endsWith("}") || trimmed.endsWith("]")) {
    const whole = parsedJson(trimmed);
    if (whole) return { prose: "", json: whole };
    const marker = trimmed.endsWith("}") ? "\n{" : "\n[";
    for (let index = trimmed.lastIndexOf(marker); index > 0; index = trimmed.lastIndexOf(marker, index - 1)) {
      const json = parsedJson(trimmed.slice(index + 1));
      if (json) return { prose: trimmed.slice(0, index).trim(), json };
    }
  }
  return { prose: text.replace(/\n$/, "") };
}

export function StructuredOutput(props: { text: string }) {
  const parts = computed(() => splitStructured(props.text));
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

export function ToolResult(props: {
  format: ResultFormat;
  testID: string;
  title: string;
  text: () => string;
  children: () => JSX.Element;
}) {
  return (
    <View class="group relative w-full">
      <View class="sticky top-0 z-10 h-0 w-full">
        <ResultActions testID={props.testID} title={props.title} format={props.format}
          text={props.text} preview={props.children} />
      </View>
      {props.children()}
    </View>
  );
}

export function ToolDetail(props: { children: JSX.Element; follow: boolean; media?: boolean }) {
  let scroll: ScrollRef | undefined;
  let last: ScrollEvent | undefined;
  let frameHeight = 0;
  const held = signal<number | undefined>();
  const follow = pending();
  const viewLimit = () => props.media ? 360 : 320;
  return (
    <View class="w-full pb-1.5 pt-0.5">
      <Scroll scrollbar={scrollbarTheme}
        class={corner.box}
        testID={props.follow ? "stream-output" : undefined}
        ref={(ref: ScrollRef) => (scroll = ref)}
        smoothWheel
        onScroll={(event) => {
          if (props.follow) held.set(outputFloor(last, event, held(), frameHeight));
          last = event;
        }}
        style={{ maxHeight: viewLimit() }}
      >
        <View class="gap-2" style={{ minHeight: held() }} onLayout={({ bounds }) => {
          if (!props.follow) return;
          follow.frame(() => {
            frameHeight = bounds.size.height;
            if (props.follow && held() === undefined && frameHeight > viewLimit()) {
              scroll?.scrollTo({ y: frameHeight, animated: false });
            }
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
    <ToolResult testID="tool-command" format="command" title={t("result.command")} text={() => props.command}>
      {() => <View class="w-full" testID="tool-command"><CodeBlock code={props.command.trim()} language="sh" /></View>}
    </ToolResult>
  );
}

export function FileHeader(props: { path: string; label: string; canOpen: boolean; line?: number; trailer?: string; children?: JSX.Element }) {
  const host = ResultContext();
  const scope = ThreadScopeContext();
  return (
    <View class="min-w-0 flex-row items-center gap-1.5 border-b border-line-1 px-3 py-1.5">
      <Icon name="file" size={14} tone={props.canOpen ? "reference" : "3"} />
      <If when={props.canOpen} else={<Txt size="small" tone="2" lines={1} shrink middle>{props.label}</Txt>}>
        <Pressable
          shape="reference"
          label={t("detail.openFile", { path: props.label })}
          testID="tool-file-open"
          onPress={() => openFile({ host, testID: "tool-file", subject: {
            kind: "workspace", envId: scope.envId() ?? "", threadId: scope.threadId(), path: props.path, line: props.line,
          } })}
        >
          <Txt size="small" tone="reference" lines={1} shrink middle>{props.label}</Txt>
        </Pressable>
      </If>
      <View class="min-w-0 flex-1" />
      <If when={props.trailer}>{(trailer) => <Txt size="small" tone="4" tabular>{trailer()}</Txt>}</If>
      {props.children}
    </View>
  );
}

export function DetailFrame(props: { children: JSX.Element; testID?: string; padded?: boolean }) {
  return (
    <View testID={props.testID} class={`w-full overflow-hidden ${well}`} classList={{ "gap-2 px-3 py-2": props.padded === true }}>
      {props.children}
    </View>
  );
}

export function CommandOutput(props: { head: string; tail: string; omitted: number; partial?: string }) {
  const head = computed(() => stripAnsi(props.head).replace(/\n$/, ""));
  const tail = computed(() => stripAnsi(props.tail).replace(/\n$/, ""));
  const omitted = () => props.omitted > 0 ? t("detail.omitted", { bytes: props.omitted }) : "";
  const text = () => [head(), omitted(), tail()].filter(Boolean).join("\n");
  return (
    <ToolResult testID="tool-output" format="output" title={t("result.output")} text={text}>
      {() => (
        <View class="w-full" selectable>
          <If when={props.partial}><Txt size="small" tone="3" italic>{props.partial}</Txt></If>
          <If when={head()}><Txt size="code" tone="3">{head()}</Txt></If>
          <If when={omitted()}><Txt size="code" tone="4" italic>{omitted()}</Txt></If>
          <If when={tail()}><Txt size="code" tone="3">{tail()}</Txt></If>
        </View>
      )}
    </ToolResult>
  );
}
