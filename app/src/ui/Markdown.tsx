import { HOST_LINK, linkMenu, mayHaveHostLinks, routeLinks, type MessageLinks } from "./MessageLinks";
import { ImagePreview } from "./ImagePreview";
import { computed, Image, signal, untracked, View, type JSX, type ListRef, type Modifiers, type ViewRef } from "nsh";
import { rememberRecent } from "../lib/collections";
import { watch } from "../lib/reactive";
import { pending } from "../lib/timers";
import { TextView, type TextViewBlock, type TextViewClasses, type TextViewCodeBlock, type TextViewCustomNode, type TextViewDocument, type TextViewImage, type TextViewTable } from "nsh/base";
import { t } from "nsh/i18n";
import { codeText } from "./appearance";
import { codeLook, CodeResult, TableActions, type CodeLook } from "./MarkdownResult";
import { readableMarkdown } from "./markdownSource";
import { MERMAID, MermaidBlock } from "./Mermaid";
import { ResultContext, SelectedText } from "./Result";
import { steadyImage } from "./steadyImage";
import { VirtualRows } from "./VirtualRows";
import { bodyText, well } from "./styles";

export type MarkdownTag = TextViewCustomNode;

export type MarkdownImageResolver = (src: () => string) => {
  key: () => string | null;
  src: () => string | null | undefined;
  download?: () => void;
  materialize?: () => Promise<string>;
  copyPath?: () => void;
  reveal?: { label: string; run: () => void };
};

export type MarkdownProps = {
  text: string;
  transformText?: (text: string) => string;
  streaming?: boolean;
  windowed?: boolean;
  size?: "body" | "step" | "small";
  testID?: string;
  onLinkPress?: (url: string, modifiers: Modifiers) => void;
  onReveal?: (view: ViewRef) => void;
  hostLinks?: MessageLinks;
  tags?: string[];
  renderTag?: (node: TextViewCustomNode) => JSX.Element;
  resolveImage?: MarkdownImageResolver;
};

const IMAGE_MAX = 480;
const UNSIZED = { width: 480, height: 270 };

type ImageSize = { width: number; height: number };

function imageStyle(image: TextViewImage, natural: ImageSize) {
  const ratio = natural.width / natural.height;
  const fromHeight = typeof image.height === "number" ? image.height * ratio : natural.width;
  const asked = typeof image.width === "number" ? image.width : fromHeight;
  return { width: Math.min(asked, IMAGE_MAX, IMAGE_MAX * ratio), aspectRatio: ratio };
}

const measuredImages = new Map<string, ImageSize>();

function MarkdownImage(props: { image: TextViewImage; resolve: MarkdownImageResolver }) {
  const loaded = props.resolve(() => props.image.src);
  const natural = signal<{ key: string; size: ImageSize } | null>(null);
  const identity = () => loaded.key() ?? props.image.src;
  const size = () => {
    const current = natural();
    const key = identity();
    return current?.key === key ? current.size : measuredImages.get(key) ?? UNSIZED;
  };
  const measure = (size: ImageSize) => {
    if (size.width <= 0 || size.height <= 0) return;
    const key = identity();
    natural.set({ key, size });
    if (loaded.key()) rememberRecent(measuredImages, key, size, 200);
  };
  const failed = signal<string | null>(null);
  const shown = () => {
    const url = loaded.src();
    return url === failed() ? null : url;
  };
  const steady = steadyImage(identity, shown);
  return (
    <ImagePreview src={shown()} download={loaded.download} materialize={loaded.materialize} copyPath={loaded.copyPath} reveal={loaded.reveal} name={props.image.alt ?? ""} unavailable={props.image.alt ?? undefined} testID="markdown-image"
      placeholder={<View class="max-w-full rounded-(--radius-box) bg-surface-1" style={imageStyle(props.image, size())} />}>
      {(url) => (
        <Image
          testID="markdown-image"
          src={url()}
          placeholder={steady.placeholder()}
          role="image"
          accessibilityLabel={props.image.alt ?? ""}
          class="max-w-full rounded-(--radius-box) object-contain"
          style={imageStyle(props.image, size())}
          onLoad={({ size }) => { measure(size); steady.done(); }}
          onError={() => failed.set(url())}
        />
      )}
    </ImagePreview>
  );
}

const bodyParts: TextViewClasses = {
  root: "text-prose",
  heading: "text-fg-1 font-semibold",
  heading1: "text-[21px] leading-7 tracking-tight",
  heading2: "text-[18px] leading-6 tracking-tight",
  heading3: "text-[16px] leading-6",
  heading4: "text-[15px] leading-6",
  heading5: "text-[15px] leading-6",
  heading6: "text-[15px] leading-6 text-fg-2",
  strong: "text-fg-1",
  strikethrough: "text-fg-3",
  highlight: "rounded-(--radius-glyph) bg-warning/20 text-fg-1",
  link: "rounded-(--radius-glyph) text-reference no-underline hover:bg-reference-hover",
  code: "rounded-(--radius-glyph) bg-surface-2 px-1 font-mono text-[13px] text-fg-1",
  keyboard: "rounded-(--radius-glyph) bg-surface-3 px-1.5 font-mono text-[12px] text-fg-2",
  codeBlock: `my-1 border-0 ${well}`,
  codeBlockHeader: "p-1.5",
  list: "gap-1",
  listMarker: "text-fg-3",
  taskMarker: "rounded-(--radius-glyph) border-line-2",
  taskMarkerChecked: "border-ink bg-ink text-on-ink",
  blockquote: "border-l-2 border-line-2 pl-3.5 text-fg-3",
  alert: `border-0 px-3.5 py-2.5 text-prose ${well}`,
  table: "group relative my-1 overflow-hidden rounded-(--radius-box) border border-line-1",
  tableScroll: "-z-10 -mr-px -mb-px",
  tableGrid: "border-0",
  tableHead: "bg-surface-1",
  tableCell: "border-line-1 px-3 py-1.5 text-[14px] leading-[22px]",
  tableHeaderCell: "text-[13px] font-medium text-fg-2",
  math: "text-fg-1",
  mathBlock: "my-1 text-fg-1",
  rule: "my-2 border-line-1",
  details: `px-3.5 py-2 ${well}`,
  summary: "text-fg-2",
  summaryMarker: "mr-1.5 text-fg-3",
  footnotes: "mt-2 gap-1 border-t border-line-1 pt-3 text-[13px] leading-5 text-fg-3",
  footnoteLabel: "text-fg-4",
  footnoteReference: "rounded-(--radius-glyph) text-reference hover:bg-reference-hover",
  image: "rounded-(--radius-box)",
};

const smallParts: TextViewClasses = {
  ...bodyParts,
  root: "text-fg-2",
  heading1: "text-[14px] leading-5",
  heading2: "text-[13px] leading-5",
  heading3: "text-[12px] leading-[18px]",
  heading4: "text-[12px] leading-[18px]",
  heading5: "text-[12px] leading-[18px]",
  heading6: "text-[12px] leading-[18px] text-fg-3",
  code: "rounded-(--radius-glyph) bg-surface-2 px-[3px] font-mono text-[11.5px] text-fg-1",
  tableCell: "border-line-1 px-2.5 py-1 text-[12px] leading-[18px]",
  tableHeaderCell: "text-[12px] font-medium text-fg-2",
};

export function markdownParts(small = false): TextViewClasses {
  return small
    ? { ...smallParts, codeBlockCode: `px-3 py-2.5 ${codeText(12, 18)} text-fg-2` }
    : { ...bodyParts, codeBlockCode: `px-3.5 py-3 ${codeText(13, 20)} text-fg-2` };
}

function CodeFence(props: { code: string; language: string; small: boolean }) {
  const results = ResultContext();
  const around = SelectedText();
  return (
    <TextView
      selectable={!around}
      document={{ blocks: [{ type: "codeBlock", language: props.language, code: props.code }] }}
      class={`text-prose ${props.small ? "text-[12px] leading-[18px]" : bodyText()}`}
      codeBlockActions={results ? [] : [{ id: "copy", label: t("thread.copy") }]}
      classes={markdownParts(props.small)}
    />
  );
}

type CodeSample = { language: string; code: string };

const SAMPLE = { least: 320, most: 1024 };
const timedLanguages = new Set<string>();

function untimedCode(text: string): CodeSample | null {
  const fence = Math.max(text.lastIndexOf("```"), text.lastIndexOf("~~~"));
  const start = text.indexOf("\n", fence) + 1;
  if (fence < 0 || start === 0 || text.length - start < SAMPLE.least) return null;
  const language = /^[`~]+[ \t]*([\w+#.-]+)/.exec(text.slice(fence, start))?.[1]?.toLowerCase();
  if (!language || timedLanguages.has(language)) return null;
  timedLanguages.add(language);
  return { language, code: `\n${text.slice(start, start + SAMPLE.most)}` };
}

const blockGap = 11.25;
const headingRoom = [18.45, 20.75, 12.55, 9.75, 9.75, 9.75];
const headingRoomAfterHeading = [4.95, 0.75, 0, 0, 0, 0];

function keepsState(block: TextViewBlock): boolean {
  switch (block.type) {
    case "details":
    case "custom":
      return true;
    case "blockquote":
      return block.children.some(keepsState);
    case "list":
      return block.items.some(item => item.children.some(keepsState));
    case "codeBlock":
    case "table":
    case "paragraph":
    case "heading":
    case "math":
    case "rule":
      return false;
  }
}

export type MarkdownPart = TextViewDocument & { room?: number };
type MarkdownSection = MarkdownPart | MarkdownPart[];

const FOOTNOTE = "footnote-";
const ANCHOR_LINK = /(?:\]\(\s*<?|\]:\s*<?|\bhref\s*=\s*["']?)#([^\s)>"']+)/gi;
const anchorName = (address: string) => {
  const name = address.replace(/^#/, "");
  try {
    return decodeURIComponent(name).toLowerCase();
  } catch {
    return name.toLowerCase();
  }
};
const anchorsIn = (markdown: string): ReadonlySet<string> =>
  new Set(markdown.includes("#") ? [...markdown.matchAll(ANCHOR_LINK)].map((match) => anchorName(match[1] ?? "")) : []);
const noAnchors: ReadonlySet<string> = new Set();
const headed = (part: MarkdownPart) => part.blocks[0]?.type === "heading" ? part.blocks[0].anchor?.toLowerCase() : undefined;

export function markdownSections(document: TextViewDocument, anchors = noAnchors): MarkdownSection[] | undefined {
  const { blocks, footnotes } = document;
  const minimum = 48;
  const target = (index: number) => {
    const block = blocks[index];
    return index > 0 && block?.type === "heading" && !!block.anchor && anchors.has(block.anchor.toLowerCase());
  };
  const part = (from: number, until: number): MarkdownPart => {
    const [first, before] = [blocks[from], blocks[from - 1]];
    const room = first?.type === "heading" && before
      ? (before.type === "heading" ? headingRoomAfterHeading : headingRoom)[first.level - 1]
      : undefined;
    return room ? { blocks: blocks.slice(from, until), room } : { blocks: blocks.slice(from, until) };
  };
  const sections: MarkdownSection[] = [];
  const keep = (from: number, until: number) => {
    for (let start = from; start < until;) {
      let end = start + 1;
      while (end < until && !target(end)) end++;
      sections.push(part(start, end));
      start = end;
    }
  };
  let pages: MarkdownPart[] = [];
  let fixed = 0;
  let run = 0;
  const flush = (until: number) => {
    if (pages.length > 1 && until - run >= minimum) {
      keep(fixed, run);
      sections.push(pages);
      fixed = until;
    }
    pages = [];
  };
  if (blocks.length >= minimum) {
    for (let start = 0; start < blocks.length;) {
      let end = start + 1;
      while (end < blocks.length && !target(end) && (end < start + 8 || blocks[end]?.type === "heading")) end++;
      const page = part(start, end);
      if (page.blocks.some(keepsState)) {
        flush(start);
        run = end;
      } else pages.push(page);
      start = end;
    }
    flush(blocks.length);
  }
  keep(fixed, blocks.length);
  if (footnotes?.length) sections.push({ blocks: [], footnotes });
  return sections.length > 1 || Array.isArray(sections[0]) ? sections : undefined;
}

function anchorSpots(reveal: (view: ViewRef) => void) {
  const views = new Map<string, ViewRef>();
  const lists: { names: (string | undefined)[]; list: ListRef }[] = [];
  const settle = pending();
  return {
    view: (name: string | undefined) => (view: ViewRef) => { if (name) views.set(name, view); },
    list: (names: (string | undefined)[]) => (list: ListRef) => { lists.push({ names, list }); },
    go: (name: string) => {
      const view = views.get(name);
      if (view) return reveal(view);
      const found = lists.findLast(({ names }) => names.includes(name));
      if (!found) return;
      const show = () => found.list.scrollToIndex({ index: found.names.indexOf(name), viewPosition: 0, animated: false });
      show();
      settle.frame(show);
    },
  };
}

export function Markdown(props: MarkdownProps) {
  const results = ResultContext();
  const small = () => props.size === "small";
  const font = () => {
    if (small()) return "text-[12px] leading-[18px]";
    return props.size === "step" ? "text-[14px] leading-[22px]" : bodyText();
  };
  const looks = () => (props.size === "step" ? { ...markdownParts(), root: "text-fg-2" } : markdownParts(small()));
  const streaming = computed(() => props.streaming === true);
  const options = computed(() => ({ streaming: streaming() }));
  const extensions = computed(() => [
    ...(props.tags ?? []).map((tag) => ({ name: tag, tag })),
    { name: MERMAID, language: MERMAID },
  ]);
  const actions = computed(() => [{ id: "copy", label: t("thread.copy") }]);
  const renderImage = computed(() => {
    const resolve = props.resolveImage;
    return resolve ? (image: TextViewImage) => <MarkdownImage image={image} resolve={resolve} /> : undefined;
  });
  const custom = (node: TextViewCustomNode) => {
    if (node.name === HOST_LINK && node.attributes?.url && props.hostLinks) {
      return props.hostLinks.render(node.attributes.url, node.text ?? node.attributes.url);
    }
    if (node.name === MERMAID) {
      return <MermaidBlock code={node.text ?? ""} streaming={streaming()}
        codeView={(code) => <CodeFence code={code} language={MERMAID} small={small()} />} />;
    }
    return props.renderTag?.(node) ?? <View />;
  };
  const spots = anchorSpots((view) => (props.onReveal ? props.onReveal(view) : view.reveal({ vertical: "start", animated: false })));
  const pressLink = (url: string, modifiers: Modifiers) => {
    if (!url.startsWith("#")) return props.onLinkPress?.(url, modifiers);
    const name = anchorName(url);
    spots.go(name.startsWith(FOOTNOTE) ? FOOTNOTE : name);
  };
  const codeLooks = new Map<string, CodeLook>();
  const lookOf = (block: TextViewCodeBlock) => {
    const key = `${block.language ?? ""}\n${block.code}`;
    const look = codeLooks.get(key) ?? codeLook(block);
    codeLooks.set(key, look);
    return look;
  };
  const code = (block: TextViewCodeBlock) => <CodeResult block={block} look={lookOf(block)} small={small()} />;
  const table = (value: TextViewTable) => (
    <TableActions table={value} classes={markdownParts(small())} renderCustom={custom}
      renderImage={renderImage()} onLinkPress={({ url, modifiers }) => pressLink(url, modifiers)} />
  );
  let latest = untracked(() => props.text);
  let shown = latest;
  const visible = signal(latest);
  const markdown = computed(() => readableMarkdown(props.transformText ? props.transformText(visible()) : visible()));
  const anchors = computed(() => streaming() ? noAnchors : anchorsIn(markdown()));
  const jumps = computed(() => !streaming() && (anchors().size > 0 || markdown().includes("[^")));
  const windowed = computed(() => props.windowed && !streaming() && markdown().length >= 8192 && markdown().includes("\n"));
  const parsed = computed(() => {
    const links = props.hostLinks;
    if (!windowed() && !jumps() && (!links || !mayHaveHostLinks(markdown()))) return undefined;
    return routeLinks(TextView.parse(markdown(), options(), extensions()), links);
  });
  const sections = computed(() => {
    const document = (windowed() || jumps()) && parsed();
    return document ? markdownSections(document, anchors()) : undefined;
  });
  const sample = signal<CodeSample | null>(null);
  const frame = pending();
  const show = () => {
    if (latest === shown) return;
    shown = latest;
    visible.set(latest);
    if (!untracked(streaming)) return;
    const code = untimedCode(latest);
    if (code) sample.set(code);
    frame.frame(show);
  };
  watch(() => [props.text, streaming()] as const, ([text, live]) => {
    latest = text;
    if (!live) {
      frame.cancel();
      sample.set(null);
    }
    if (!frame.waiting()) show();
  });
  const around = SelectedText();
  const text = (part?: () => TextViewDocument) => (
    <TextView
      testID={part ? undefined : props.testID}
      selectable={!around}
      {...linkMenu(props.hostLinks)}
      markdown={part || parsed() ? undefined : markdown()}
      document={part ? part() : parsed()}
      options={options()}
      extensions={extensions()}
      renderCustom={custom}
      renderImage={renderImage()}
      onLinkPress={({ url, modifiers }) => pressLink(url, modifiers)}
      class={`text-prose ${font()}`}
      codeBlockActions={results ? [] : actions()}
      renderCodeBlock={results && !streaming() ? code : undefined}
      renderTableActions={results && !streaming() ? table : undefined}
      classes={looks()}
      streamingCaret={
        streaming() ? <View class="ml-0.5 h-[12px] w-[2px] rounded-full bg-fg-3" /> : undefined
      }
    />
  );
  const placed = (part: () => MarkdownPart, ref?: (view: ViewRef) => void) => (
    <View ref={ref} class="w-full" style={{ paddingTop: part().room }}>{text(part)}</View>
  );
  return (
    <>
      <If when={sections()} else={text()}>
        {(chunks) => (
          <View selectable testID={props.testID} class="w-full" style={{ gap: blockGap }}>
            <Each of={chunks()}>
              {(chunk) => {
                const section = untracked(chunk);
                if (!Array.isArray(section)) return placed(() => section, spots.view(section.footnotes ? FOOTNOTE : headed(section)));
                return (
                  <VirtualRows each={section} keyExtractor="index" estimatedItemSize={480} gap={blockGap} listRef={spots.list(section.map(headed))}>
                    {(part) => placed(part)}
                  </VirtualRows>
                );
              }}
            </Each>
          </View>
        )}
      </If>
      <If when={sample()}>
        {(code) => <TextView class="hidden" document={{ blocks: [{ type: "codeBlock", ...code() }] }} />}
      </If>
    </>
  );
}
