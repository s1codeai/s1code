import { cleanup, context, inputModality, Keyboard, keymap, Scroll, signal, untracked, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { nextFrame, pending } from "../lib/timers";
import { sustained, watch } from "../lib/reactive";
import { ControlRow } from "./ControlRow";
import { IconButton } from "./IconButton";
import { Pressable } from "./Pressable";
import { toolbarFrame } from "./styles";
import { Txt } from "./Txt";
import { scrollbarTheme } from "./scrollbar";

type Area = { width: number; height: number };
type Preview = (size: () => Area) => JSX.Element;
export type ReaderPage = { key: string; title: string; render: Preview; thumb: () => JSX.Element; download?: () => void };
type Opening = { title: string; testID: string; render: Preview; image?: boolean; download?: () => void; trigger?: ViewRef; remove?: () => void; pages?: { start: number; list: ReaderPage[] } };
type Reader = Opening & { byKeyboard: boolean };

export type ResultFormat = "code" | "table" | "mermaid" | "command" | "output" | "diff" | "text" | "html" | "image";

export type ResultQuote = { itemId: string; threadId?: string; format: ResultFormat; title: string; value: string; materialize?: () => Promise<string> };
export const ResultSource = context<() => string>(() => "");
export type ResultPosition = (format: ResultFormat, text: () => string, view: ViewRef) => Promise<boolean>;
export const ResultLocator = context<() => ResultPosition | undefined>(() => undefined);

export type ResultCopier = { copied: () => boolean; copy: (text: string) => void };
export type ResultHost = {
  reading: () => boolean;
  quote?: (quote: ResultQuote) => void;
  open: (reader: Opening) => void;
  copier: () => ResultCopier;
};

export const ResultContext = context<ResultHost | null>(null);
export const PageReady = context<() => void>(() => {});

const PAGE_HOLD_MS = 300;

const activeActions = signal<object | null>(null);

export function trackingResultPointer() {
  return activeActions() !== null;
}

export function clearResultPointer() {
  activeActions.set(null);
}

export function framePointer() {
  const token = {};
  const hovered = () => activeActions() === token;
  const leave = () => { if (hovered()) clearResultPointer(); };
  cleanup(leave);
  return { hovered, change: (over: boolean) => over ? activeActions.set(token) : leave() };
}

let dismiss: (() => void) | undefined;

export function dismissResult() {
  dismiss?.();
}

function Pages(props: { page: Pick<ReaderPage, "key" | "render">; area: () => Area }) {
  const ready = signal(untracked(() => props.page));
  const late = sustained(() => ready().key !== props.page.key, PAGE_HOLD_MS);
  const shown = () => late() ? props.page.key : ready().key;
  const mounted = () => ready().key === props.page.key ? [props.page] : [ready(), props.page];
  return (
    <Each of={mounted()} key={(page) => page.key}>
      {(page) => {
        const { key, render } = untracked(page);
        const waiting = () => shown() !== key;
        const report = () => untracked(() => { if (props.page.key === key) ready.set(props.page); });
        return (
          <View class="absolute inset-0 items-center justify-center" classList={{ "opacity-0": waiting() }}
            style={{ pointerEvents: waiting() ? "none" : "box-none" }} accessibilityElementsHidden={waiting()}>
            <PageReady.Provider value={report}>{render(props.area)}</PageReady.Provider>
          </View>
        );
      }}
    </Each>
  );
}

function ReaderView(props: { reader: Reader; close: () => void }) {
  const area = signal<Area>({ width: 0, height: 0 });
  const pages = () => props.reader.pages?.list ?? [];
  const index = signal(props.reader.pages?.start ?? 0);
  const page = () => pages()[index()];
  const title = () => page()?.title ?? props.reader.title;
  const turn = (step: number) => {
    const next = index() + step;
    if (next >= 0 && next < pages().length) index.set(next);
  };
  let closeButton: ViewRef | undefined;
  if (props.reader.byKeyboard) nextFrame(() => closeButton?.focus());
  const inside = signal(false);
  watch(inside, (focused) => keymap.bind({
    escape: props.close,
    arrowleft: () => turn(-1),
    arrowright: () => turn(1),
  }, focused ? { when: "always", overFocused: true } : { when: "notEditing" }));
  return (
    <View testID={props.reader.testID} class="absolute inset-0 z-30 overflow-hidden bg-background"
      onFocusIn={() => inside.set(true)} onFocusOut={() => inside.set(false)}>
      <View class="absolute inset-0" testID="result-backdrop" focusable={false} onPress={props.close} />
      <View style={{ pointerEvents: "box-none" }} class="h-11 shrink-0 flex-row items-center gap-2 pl-4 pr-2">
        <View class="flex-1 pointer-events-none"><Txt size="small" tone="3" lines={1} middle>{title()}</Txt></View>
        <If when={pages().length > 1}>
          <View class="pointer-events-none pr-1"><Txt testID="result-page" size="small" tone="4" tabular>{t("result.page", { index: index() + 1, count: pages().length })}</Txt></View>
        </If>
        <If when={page()?.download ?? props.reader.download}>
          {(download) => <IconButton icon="download" label={t("files.download")} testID="result-download" onPress={() => download()()} />}
        </If>
        <If when={props.reader.remove}>
          {(remove) => <IconButton icon="trash" label={t("result.remove")} testID="result-remove"
            onPress={() => { props.close(); remove()(); }} />}
        </If>
        <IconButton icon="close" label={t("common.close")} onPress={props.close}
          testID="dialog-close" buttonRef={button => { closeButton = button; }} />
      </View>
      <View class="mb-4 min-h-0 flex-1 flex-row items-center" style={{ pointerEvents: "box-none" }}>
        <View class="w-14 shrink-0 items-center" style={{ pointerEvents: "box-none" }}>
          <If when={pages().length > 1}>
            <IconButton icon="chevron-left" label={t("result.previous")} testID="result-previous" focusable={false}
              disabled={index() === 0} onPress={() => turn(-1)} />
          </If>
        </View>
        <View class="h-full min-h-0 min-w-0 flex-1 items-center justify-center"
          style={{ pointerEvents: "box-none" }} onLayout={({ bounds }) => area.set(bounds.size)}>
          <If when={area().height > 0 && area().width > 0}>
            <If when={props.reader.image} else={
              <Scroll scrollbar={scrollbarTheme} testID="result-subject" maximumZoomScale={4} smoothWheel class="max-h-full min-h-0 w-full shrink" contentClass="w-full">
                {props.reader.render(area)}
              </Scroll>
            }>
              <Pages page={page() ?? { key: props.reader.testID, render: props.reader.render }} area={area} />
            </If>
          </If>
        </View>
        <View class="w-14 shrink-0 items-center" style={{ pointerEvents: "box-none" }}>
          <If when={pages().length > 1}>
            <IconButton icon="chevron-right" label={t("result.next")} testID="result-next" focusable={false}
              disabled={index() === pages().length - 1} onPress={() => turn(1)} />
          </If>
        </View>
      </View>
      <If when={pages().length > 1}>
        <View class="mb-4 h-11 shrink-0 flex-row justify-center gap-1.5 px-4" style={{ pointerEvents: "box-none" }} testID="result-pages">
          <Each of={pages()} key="index">
            {(entry, at) => (
              <Pressable label={entry().title} shape="inline" focusable={false} testID={`result-page-${at()}`} onPress={() => index.set(at())}>
                <View class="h-11 w-16 overflow-hidden rounded-(--radius-compact)" classList={{ "opacity-40": at() !== index() }}>
                  {entry().thumb()}
                </View>
              </Pressable>
            )}
          </Each>
        </View>
      </If>
    </View>
  );
}

export function ResultPane(props: { scope: string; quote?: ResultHost["quote"]; copier: ResultHost["copier"]; children: JSX.Element }) {
  const reader = signal<Reader | null>(null);
  const clear = () => {
    if (dismiss === clear) dismiss = undefined;
    reader.set(null);
  };
  const close = () => {
    const closed = reader();
    clear();
    if (closed?.byKeyboard) closed.trigger?.focus();
  };
  const open = (next: Opening) => {
    dismissResult();
    dismiss = clear;
    const byKeyboard = inputModality() === "keyboard";
    if (!byKeyboard) {
      Keyboard.dismiss();
      next.trigger?.blur();
    }
    reader.set({ ...next, byKeyboard });
  };
  watch(() => props.scope, clear);
  cleanup(clear);
  return (
    <ResultContext.Provider value={{ open, reading: () => !!reader(), get quote() { return props.quote; }, copier: props.copier }}>
      {props.children}
      <If when={reader()}>
        {(current) => (
          <ReaderView reader={current()} close={close} />
        )}
      </If>
    </ResultContext.Provider>
  );
}

type ActionProps = {
  title: string;
  format: ResultFormat;
  testID: string;
  text?: () => string;
  quoteText?: () => string;
  materialize?: () => Promise<string>;
  download?: () => void;
  preview?: Preview;
  children?: JSX.Element;
  pinned?: boolean;
  raised?: boolean;
};

export function ResultActions(props: ActionProps) {
  const host = ResultContext();
  const copier = host?.copier();
  const source = ResultSource();
  const quote = () => props.quoteText ?? props.text;
  const focus = framePointer();
  const locate = ResultLocator();
  const located = signal(false);
  const reset = pending();
  let anchor: ViewRef | undefined;
  watch(locate, position => {
    if (!position) return;
    nextFrame(() => {
      const text = quote();
      if (!text || !anchor) return;
      void position(props.format, text, anchor).then(found => {
        if (!found) return;
        located.set(true);
        reset.after(1400, () => located.set(false));
      });
    });
  });
  const canQuote = () => !!host?.quote && !!quote() && (props.format === "image" || source().length > 0);
  let trigger: ViewRef | undefined;
  const insert = () => host?.quote?.({
    itemId: source(), title: props.title, format: props.format, value: quote()?.() ?? "", materialize: props.materialize,
  });
  const enlarge = () => {
    const render = props.preview;
    if (render) host?.open({ title: props.title, testID: `${props.testID}-preview`, render, trigger, image: props.format === "image", download: props.download });
  };
  return (
    <If when={host}>
      <If when={located()}>
        <View testID="result-location" class="pointer-events-none absolute left-0 top-0 z-10 h-6 w-0.5 rounded-full bg-reference" />
      </If>
      <View class={`absolute right-1 z-10 shadow-sm ${toolbarFrame}`}
        ref={view => { anchor = view; }}
        onFocusIn={() => focus.change(true)}
        onFocusOut={() => focus.change(false)}
        classList={{
          "top-0": !props.raised,
          "-top-2": !!props.raised,
          "opacity-0": !props.pinned && !focus.hovered(),
          "group-hover:opacity-100": !trackingResultPointer(),
        }}
        testID={`${props.testID}-actions`}>
        <ControlRow height={24}>
        <If when={canQuote()}>
          <IconButton icon="reply" label={t("result.quote")}
            testID={`${props.testID}-quote`}
            onPress={insert} />
        </If>
        <If when={props.text}>
          {(text) => (
            <IconButton icon={copier?.copied() ? "check" : "copy"} label={copier?.copied() ? t("toast.copied") : t("thread.copy")}
              testID={`${props.testID}-copy`} onPress={() => copier?.copy(text()())} />
          )}
        </If>
        <If when={props.download}>
          {(download) => <IconButton icon="download" label={t("files.download")}
            testID={`${props.testID}-download`} onPress={() => download()()} />}
        </If>
        <If when={props.preview}>
          <IconButton icon="maximize" label={t("result.enlarge")}
            testID={`${props.testID}-enlarge`} buttonRef={button => { trigger = button; }} onPress={enlarge} />
        </If>
        {props.children}
        </ControlRow>
      </View>
    </If>
  );
}
