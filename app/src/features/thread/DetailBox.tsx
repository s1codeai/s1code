import { effect, Scroll, View, type JSX, type ScrollRef } from "nsh";
import { t } from "nsh/i18n";
import { Frame } from "../../ui/Frame";
import type { Tone } from "../../ui/Icon";
import { Txt } from "../../ui/Txt";

type TextTone = "1" | "2" | "3" | "4";
type AnsiSpan = { text: string; tone: Tone; bold: boolean };
type AnsiBlock = { plain: string; spans?: undefined } | { plain?: undefined; spans: AnsiSpan[] };

const ANSI_ESCAPE = /\x1b(?:\[([0-9;?]*)([A-Za-z])|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])/g;

function applySgr(codes: string, baseTone: Tone, state: { tone: Tone; bold: boolean }) {
  const parts = codes.length === 0 ? [0] : codes.split(";").map((part) => (part === "" ? 0 : Number(part)));
  for (let i = 0; i < parts.length; i += 1) {
    const code = parts[i];
    if (code === undefined || Number.isNaN(code)) continue;
    if (code === 38 || code === 48) {
      const mode = parts[i + 1];
      if (mode === 5) i += 2;
      else if (mode === 2) i += 4;
      continue;
    }
    switch (code) {
      case 0:
        state.tone = baseTone;
        state.bold = false;
        break;
      case 1:
        state.bold = true;
        break;
      case 2:
      case 90:
        state.tone = "4";
        break;
      case 22:
        state.bold = false;
        if (state.tone === "4") state.tone = baseTone;
        break;
      case 39:
        state.tone = baseTone;
        break;
      case 31:
      case 91:
        state.tone = "destructive";
        break;
      case 32:
      case 92:
        state.tone = "success";
        break;
      case 33:
      case 93:
        state.tone = "warning";
        break;
      case 37:
      case 97:
        state.tone = "1";
        break;
      case 34:
      case 35:
      case 36:
      case 94:
      case 95:
      case 96:
        state.tone = "2";
        break;
      default:
        break;
    }
  }
}

function pushSpan(spans: AnsiSpan[], text: string, tone: Tone, bold: boolean) {
  if (!text) return;
  const last = spans.at(-1);
  if (last && last.tone === tone && last.bold === bold) {
    last.text += text;
    return;
  }
  spans.push({ text, tone, bold });
}

function ansiBlocks(text: string, baseTone: Tone): AnsiBlock[] {
  if (!text.includes("\x1b")) return [{ plain: text }];
  const state = { tone: baseTone, bold: false };
  const blocks: AnsiBlock[] = [];
  const plainLines: string[] = [];
  const flushPlain = () => {
    if (plainLines.length === 0) return;
    blocks.push({ plain: plainLines.join("\n") });
    plainLines.length = 0;
  };
  for (const line of text.replace(/\r\n/g, "\n").split("\n")) {
    const spans: AnsiSpan[] = [];
    let cursor = 0;
    ANSI_ESCAPE.lastIndex = 0;
    for (let match = ANSI_ESCAPE.exec(line); match !== null; match = ANSI_ESCAPE.exec(line)) {
      if (match.index > cursor) {
        const chunk = line.slice(cursor, match.index);
        const spanTone = state.bold && state.tone === baseTone ? "1" : state.tone;
        pushSpan(spans, chunk, spanTone, state.bold);
      }
      if (match[2] === "m") applySgr(match[1] ?? "", baseTone, state);
      cursor = match.index + match[0].length;
    }
    if (cursor < line.length) {
      const spanTone = state.bold && state.tone === baseTone ? "1" : state.tone;
      pushSpan(spans, line.slice(cursor), spanTone, state.bold);
    }
    const isPlain = spans.length === 0 || (spans.length === 1 && spans[0]?.tone === baseTone && !spans[0]?.bold);
    if (isPlain) {
      plainLines.push(spans[0]?.text ?? "");
    } else {
      flushPlain();
      blocks.push({ spans });
    }
  }
  flushPlain();
  return blocks.length > 0 ? blocks : [{ plain: "" }];
}

export function DetailBox(props: { children: JSX.Element; follow?: string; flush?: boolean; full?: boolean; testID?: string }) {
  let scroll: ScrollRef | undefined;
  effect(() => {
    if (props.full || props.follow === undefined) return;
    requestAnimationFrame(() => scroll?.scrollTo({ y: 1_000_000, animated: false }));
  });
  return (
    <View class="w-full" classList={{ "pt-[3px] pb-[7px]": !props.full }}>
      <Frame kind="detail" testID={props.testID}>
        <If
          when={!props.full}
          else={
            <View class="w-full" classList={{ "py-0": props.flush === true, "px-[11px] py-2": !props.flush }}>
              {props.children}
            </View>
          }
        >
          <Scroll ref={(ref: ScrollRef) => (scroll = ref)} class="max-h-[204px]" contentClass={props.flush ? "py-0" : "px-[11px] py-2"}>
            {props.children}
          </Scroll>
        </If>
      </Frame>
    </View>
  );
}

export function CodeText(props: { text: string; tone?: TextTone }) {
  const baseTone = () => props.tone ?? "3";
  const blocks = () => ansiBlocks(props.text, baseTone());
  return (
    <If
      when={blocks().length > 1 || blocks()[0]?.plain === undefined}
      else={
        <Txt size="code" tone={baseTone()}>
          {blocks()[0]?.plain ?? ""}
        </Txt>
      }
    >
      <View class="gap-0">
        <Each of={blocks()} key="index">
          {(block) => (
            <If
              when={block().plain !== undefined}
              else={
                <View class="flex-row flex-wrap">
                  <Each of={block().spans ?? []} key="index">
                    {(span) => (
                      <Txt size="code" tone={span().tone} weight={span().bold ? "semibold" : undefined}>
                        {span().text}
                      </Txt>
                    )}
                  </Each>
                </View>
              }
            >
              <Txt size="code" tone={baseTone()}>
                {block().plain ?? ""}
              </Txt>
            </If>
          )}
        </Each>
      </View>
    </If>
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
    <View class="w-full pt-[3px] pb-[7px]">
      <View class="border-l-2 border-line-2 pl-3">{props.children}</View>
    </View>
  );
}
