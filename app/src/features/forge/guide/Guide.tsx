import { computed, keymap, Scroll, signal, View, type ScrollRef } from "nsh";
import { t } from "nsh/i18n";
import { tn } from "../../../i18n/format";
import { searchOpen } from "../../../shared/dialogs";
import { settingsIn } from "../../../store/session";
import type { ForgeTargetView, GuideAttentionKind, GuideExcerptView, GuideStopView, ReviewGuideView } from "../../../store/types";
import { Button } from "../../../ui/Button";
import { IconButton } from "../../../ui/IconButton";
import { isWide } from "../../../ui/layout";
import { Markdown } from "../../../ui/Markdown";
import { MenuItem } from "../../../ui/Menu";
import { diffColors } from "../../../ui/PatchView";
import { Pressable } from "../../../ui/Pressable";
import { Txt } from "../../../ui/Txt";
import { openWebLink } from "../../thread/open";
import type { GuideJump } from "./position";
import { guideKey, type GuideWriter } from "./writer";
import { scrollbarTheme } from "../../../ui/scrollbar";

type TourProps = {
  target: ForgeTargetView;
  writer: GuideWriter;
  url: string;
  onOpen: (jump: GuideJump) => void;
  onAsk?: (message: string) => void;
};

function writeLabel(writer: GuideWriter) {
  return writer.guide() ? t("guide.rewrite") : t("guide.write");
}

export function GuideMenuItem(props: { writer: GuideWriter }) {
  const writer = props.writer;
  return (
    <If when={writer.allowed()}>
      <MenuItem label={writer.running() ? t("guide.writing") : writeLabel(writer)}
        disabled={writer.disabled()} testID="pr-guide-menu" onSelect={() => void writer.write()} />
    </If>
  );
}

function WriteButton(props: { writer: GuideWriter }) {
  const writer = props.writer;
  return (
    <If when={writer.allowed()}>
      <If when={writer.unavailable()} else={
        <Button size="small" variant="outline" testID="pr-guide-write" busy={writer.running()}
          disabled={writer.disabled()} onPress={() => void writer.write()}
          label={writer.failure() ? t("guide.retry") : writeLabel(writer)} />
      }>
        <Txt size="small" tone="warning" shrink>{t("guide.noProvider")}</Txt>
      </If>
    </If>
  );
}

export function GuideTab(props: TourProps) {
  const writer = props.writer;
  const heading = () => {
    if (writer.running()) return t("guide.writing");
    return writer.failure() ? t("guide.failed") : t("guide.empty");
  };
  return (
    <If when={writer.guide()} else={
      <Scroll scrollbar={scrollbarTheme} smoothWheel class="min-h-0 flex-1" contentClass="items-center gap-2 px-4 py-10">
        <If when={writer.error()} else={
          <If when={!writer.loading() || writer.running()} else={<Txt tone="3">{t("pr.loading")}</Txt>}>
            <Txt weight="medium">{heading()}</Txt>
            <Txt tone="3" size="small">{writer.running() ? t("guide.writingHint") : writer.failure() ?? t("guide.description")}</Txt>
            <WriteButton writer={writer} />
          </If>
        }>
          <Txt tone="3" size="small">{t("pr.loadFailed")}</Txt>
          <Button label={t("forge.retry")} onPress={() => writer.retry()} />
        </If>
      </Scroll>
    }>
      {(guide) => <Tour {...props} guide={guide()} />}
    </If>
  );
}

type Progress = { index: number; seen: Set<number> };
const progress = signal(new Map<string, Progress>());
const stopTitle = (stop: GuideStopView) => stop.otherFiles ? t("guide.other") : stop.title;

function fileCount(stop: GuideStopView) {
  const paths = new Set(stop.excerpts.map((excerpt) => excerpt.path));
  return tn("tools.files", paths.size + stop.files.length);
}

function Tour(props: TourProps & { guide: ReviewGuideView }) {
  const key = computed(() => JSON.stringify([guideKey(props.target), props.guide.headSha]));
  const steps = () => props.guide.stops;
  const current = () => progress().get(key());
  const position = () => Math.max(0, Math.min(current()?.index ?? 0, steps().length - 1));
  const expanded = signal(false);
  let scroll: ScrollRef | undefined;
  const go = (index: number) => {
    if (index < 0 || index >= steps().length) return;
    const seen = new Set(current()?.seen);
    if (index > position()) seen.add(position());
    progress.update((all) => {
      const next = new Map(all);
      next.delete(key());
      next.set(key(), { index, seen });
      return new Map([...next].slice(-100));
    });
    expanded.set(false);
    scroll?.scrollTo({ y: 0, animated: false });
  };
  const step = (delta: number) => { if (!searchOpen()) go(position() + delta); };
  keymap.bind({ j: () => step(1), k: () => step(-1) }, { when: "notEditing" });
  const rail = () => (
    <View class="gap-1">
      <Txt tone="3" size="small">{t("guide.read", { read: steps().filter((_, i) => current()?.seen.has(i)).length, total: steps().length })}</Txt>
      <Each of={steps()} key="index">
        {(stop, index) => <Pressable shape="row" selected={position() === index()} label={stopTitle(stop())} onPress={() => go(index())}>
          <View class="flex-row items-start gap-2 px-2 py-2">
            <Txt tone={stop().attention ? "warning" : "3"}>{current()?.seen.has(index()) ? "✓" : index() + 1}</Txt>
            <View class="min-w-0 flex-1">
              <Txt size="small" weight={position() === index() ? "medium" : "normal"}>{stopTitle(stop())}</Txt>
              <Txt size="small" tone={stop().attention ? "warning" : "3"}>
                {[stop().attention && t("guide.lookClosely"), fileCount(stop())].filter(Boolean).join(" · ")}
              </Txt>
            </View>
          </View>
        </Pressable>}
      </Each>
    </View>
  );
  const writer = props.writer;
  return (
    <View class="min-h-0 min-w-0 flex-1 flex-row">
      <If when={isWide() && steps().length > 0}>
        <Scroll scrollbar={scrollbarTheme} smoothWheel class="w-[216px] shrink-0 border-r border-line-1" contentClass="px-3 py-4">{rail()}</Scroll>
      </If>
      <Scroll scrollbar={scrollbarTheme} smoothWheel ref={(ref) => { scroll = ref; }} class="min-h-0 min-w-0 flex-1" contentClass="gap-4 px-4 py-3">
        <View class="flex-row flex-wrap items-center gap-1">
          <If when={steps().length > 0}>
            <Button size="small" label={t("guide.stop", { current: position() + 1, total: steps().length })}
              icon={isWide() ? undefined : "chevron-down"} disabled={isWide()} onPress={() => expanded.update((value) => !value)} />
            <IconButton icon="arrow-up" label={t("guide.previous")} disabled={!position()} onPress={() => step(-1)} />
            <IconButton icon="arrow-down" label={t("guide.next")} disabled={position() + 1 >= steps().length} onPress={() => step(1)} />
          </If>
          <View class="flex-1" />
          <WriteButton writer={writer} />
        </View>
        <If when={!isWide() && expanded()}>{rail()}</If>
        <If when={writer.running() || writer.failure() || writer.stale()}>
          <Txt tone={writer.running() ? "3" : "warning"}>{writer.running() ? t("guide.rewriting") : writer.failure() ?? t("guide.stale")}</Txt>
        </If>
        <If when={steps()[position()]} else={<Txt tone="3">{t("guide.noFiles")}</Txt>}>
          {(stop) => <Stop {...props} stop={stop()} />}
        </If>
        <If when={steps()[position() + 1]}>
          {(next) => <View class="items-end">
            <Button variant="solid" wrap icon="arrow-right" label={stopTitle(next())} onPress={() => step(1)} />
          </View>}
        </If>
      </Scroll>
    </View>
  );
}

const attention: Record<GuideAttentionKind, () => string> = {
  tradeoff: () => t("guide.tradeoff"),
  contract: () => t("guide.contract"),
  product: () => t("guide.product"),
  risk: () => t("guide.risk"),
  accessibility: () => t("guide.accessibility"),
};

const marker = (index: number) => index < 26 ? String.fromCharCode(65 + index) : String(index + 1);

type StopProps = TourProps & { stop: GuideStopView };

function Stop(props: StopProps) {
  const ask = (question: string) => props.onAsk?.(t("guide.askPrompt", { title: stopTitle(props.stop), question }));
  return (
    <View class="min-w-0 gap-3" testID="pr-guide-stop">
      <Txt size="heading" weight="semibold">{stopTitle(props.stop)}</Txt>
      <If when={props.stop.summary}>{(text) => <Markdown text={text()} onLinkPress={openWebLink} />}</If>
      <If when={props.stop.attention}>{(value) => (
        <View class="gap-1 rounded-(--radius-box) border border-line-1 bg-surface-1 px-3 py-2">
          <Txt weight="medium" tone="warning">{attention[value().kind]()}</Txt>
          <Markdown text={value().note} onLinkPress={openWebLink} />
        </View>
      )}</If>
      <Each of={props.stop.excerpts} key="index">
        {(excerpt) => <Excerpt {...props} excerpt={excerpt()} />}
      </Each>
      <If when={props.stop.notes.length}><Txt size="small" weight="medium">{t("guide.notes")}</Txt></If>
      <Each of={props.stop.notes} key="index">
        {(note, index) => <View class="gap-1">
          <Txt size="small" weight="medium">{[marker(index()), note().title, [note().path, note().line].join(":")].join(" · ")}</Txt>
          <If when={note().body}><Markdown text={note().body} size="small" onLinkPress={openWebLink} /></If>
        </View>}
      </Each>
      <If when={props.stop.files.length}><Txt size="small" weight="medium">{t("guide.files")}</Txt></If>
      <Each of={props.stop.files} key={(file) => file.path}>
        {(file) => <Pressable shape="row" disabled={props.writer.stale()} label={t("guide.inCode", { path: file().path })}
          onPress={() => props.onOpen({ path: file().path })}>
          <View class="gap-1 px-2 py-1">
            <Txt size="code">{file().path}</Txt>
            <If when={file().note}>{(text) => <Txt size="small" tone="3">{text()}</Txt>}</If>
          </View>
        </Pressable>}
      </Each>
      <If when={props.stop.questions.length}><Txt size="small" weight="medium">{t("guide.questions")}</Txt></If>
      <Each of={props.stop.questions} key="index">
        {(question) => <If when={props.onAsk} else={<Markdown text={question()} onLinkPress={openWebLink} />}>
          <Button size="small" variant="outline" icon="chat" wrap label={question()} onPress={() => ask(question())} />
        </If>}
      </Each>
      <If when={props.onAsk}>
        <View class="items-start"><Button size="small" icon="chat" label={t("guide.ask")} onPress={() => ask("")} /></View>
      </If>
    </View>
  );
}

function Excerpt(props: StopProps & { excerpt: GuideExcerptView }) {
  const markers = computed(() => props.stop.notes.map((note, index) => ({ note, letter: marker(index) }))
    .filter(({ note }) => note.path === props.excerpt.path));
  const old = () => props.excerpt.side === "old";
  const color = () => diffColors[settingsIn(props.target.envId).diff.colorScheme][old() ? "removed" : "added"];
  return (
    <View class="gap-1">
      <If when={props.excerpt.caption}>{(text) => <Txt size="small" tone="2">{text()}</Txt>}</If>
      <Pressable shape="row" testID="pr-guide-excerpt" label={t("guide.inCode", { path: props.excerpt.path })}
        disabled={props.writer.stale()} onPress={() => props.onOpen({ path: props.excerpt.path, range: props.excerpt })}>
        <View class="overflow-hidden rounded-(--radius-box) border border-line-1">
          <View class="flex-row flex-wrap items-center gap-2 px-2 py-1.5">
            <Txt grow shrink size="code">{[props.excerpt.path, [props.excerpt.start, props.excerpt.end].join("–")].join(":")}</Txt>
            <If when={old()}><Txt size="small" tone={color().tone}>{t("guide.removed")}</Txt></If>
            <Txt size="small" tone="3">{t("pr.code")}</Txt>
          </View>
          <View class={color().line}>
            <Each of={props.excerpt.lines} key="index">
              {(line, index) => <View class="px-2 py-0.5">
                <View class="flex-row gap-2">
                  <Txt tone={color().tone} size="code">{props.excerpt.start + index()} {old() ? "−" : "+"}</Txt>
                  <Txt size="code" shrink>{line()}</Txt>
                </View>
                <Each of={markers().filter(({ note }) => note.line === props.excerpt.start + index())} key="index">
                  {(item) => <Txt size="small" weight="medium">{[item().letter, item().note.title].join(" · ")}</Txt>}
                </Each>
              </View>}
            </Each>
          </View>
        </View>
      </Pressable>
    </View>
  );
}
