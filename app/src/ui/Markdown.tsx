import { HOST_LINK, mayHaveHostLinks, routeLinks, type MessageLinks } from "./MessageLinks";
import { ImagePreview } from "./ImagePreview";
import { computed, Image, signal, untracked, View, type JSX, type Modifiers } from "nsh";
import { rememberRecent } from "../lib/collections";
import { watch } from "../lib/reactive";
import { pending } from "../lib/timers";
import { TextView, type TextViewBlock, type TextViewClasses, type TextViewCodeBlock, type TextViewCustomNode, type TextViewDocument, type TextViewImage, type TextViewTable } from "nsh/base";
import { t } from "nsh/i18n";
import { codeText } from "./appearance";
import { CodeResult, TableActions } from "./MarkdownResult";
import { MERMAID, MermaidBlock } from "./Mermaid";
import { ResultContext } from "./Result";
import { VirtualRows } from "./VirtualRows";
import { bodyText, well } from "./styles";

export type MarkdownTag = TextViewCustomNode;

export type MarkdownImageResolver = (src: () => string) => {
  key: () => string | null;
  src: () => string | null | undefined;
  download?: () => void;
  materialize?: () => Promise<string>;
};

export type MarkdownProps = {
  text: string;
  transformText?: (text: string) => string;
  streaming?: boolean;
  windowed?: boolean;
  size?: "body" | "step" | "small";
  testID?: string;
  onLinkPress?: (url: string, modifiers: Modifiers) => void;
  hostLinks?: MessageLinks;
  tags?: string[];
  renderTag?: (node: TextViewCustomNode) => JSX.Element;
  resolveImage?: MarkdownImageResolver;
  diagrams?: boolean;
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
  return (
    <ImagePreview src={shown()} download={loaded.download} materialize={loaded.materialize} name={props.image.alt ?? ""} unavailable={props.image.alt ?? undefined} testID="markdown-image"
      placeholder={<View class="max-w-full rounded-(--radius-box) bg-surface-1" style={imageStyle(props.image, size())} />}>
      {(url) => (
        <Image
          testID="markdown-image"
          src={url()}
          role="image"
          accessibilityLabel={props.image.alt ?? ""}
          class="max-w-full rounded-(--radius-box) object-contain"
          style={imageStyle(props.image, size())}
          onLoad={({ size }) => measure(size)}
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
  return (
    <TextView
      selectable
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

function keepsState(block: TextViewBlock): boolean {
  switch (block.type) {
    case "details":
    case "custom":
    case "codeBlock":
    case "table":
      return true;
    case "blockquote":
      return block.children.some(keepsState);
    case "list":
      return block.items.some(item => item.children.some(keepsState));
    case "paragraph":
    case "heading":
    case "math":
    case "rule":
      return false;
  }
}

type MarkdownSection = TextViewDocument | TextViewDocument[];

export function markdownSections(document: TextViewDocument): MarkdownSection[] | undefined {
  const { blocks, footnotes } = document;
  const minimum = 48;
  if (blocks.length < minimum || footnotes?.length) return undefined;
  const sections: MarkdownSection[] = [];
  let pages: TextViewDocument[] = [];
  let fixed = 0;
  let run = 0;
  const flush = (until: number) => {
    if (pages.length > 1 && until - run >= minimum) {
      if (fixed < run) sections.push({ blocks: blocks.slice(fixed, run) });
      sections.push(pages);
      fixed = until;
    }
    pages = [];
  };
  for (let start = 0; start < blocks.length;) {
    let end = Math.min(start + 8, blocks.length);
    while (blocks[end]?.type === "heading") end++;
    const page = blocks.slice(start, end);
    if (page.some(keepsState)) {
      flush(start);
      run = end;
    } else pages.push({ blocks: page });
    start = end;
  }
  flush(blocks.length);
  if (!sections.length) return undefined;
  if (fixed < blocks.length) sections.push({ blocks: blocks.slice(fixed) });
  return sections;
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
    ...(props.diagrams ? [{ name: MERMAID, language: MERMAID }] : []),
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
  const renderCustom = computed(() => (props.renderTag || props.diagrams || props.hostLinks ? custom : undefined));
  const code = (block: TextViewCodeBlock) => <CodeResult block={block} small={small()} />;
  const table = (value: TextViewTable) => (
    <TableActions table={value} classes={markdownParts(small())} renderCustom={renderCustom()}
      renderImage={renderImage()} onLinkPress={({ url, modifiers }) => props.onLinkPress?.(url, modifiers)} />
  );
  let latest = untracked(() => props.text);
  let shown = latest;
  const visible = signal(latest);
  const markdown = computed(() => props.transformText ? props.transformText(visible()) : visible());
  const windowed = computed(() => props.windowed && !streaming() && markdown().length >= 8192 && markdown().includes("\n"));
  const parsed = computed(() => {
    const links = props.hostLinks;
    if (!windowed() && (!links || !mayHaveHostLinks(markdown()))) return undefined;
    return routeLinks(TextView.parse(markdown(), options(), extensions()), links);
  });
  const sections = computed(() => {
    const document = windowed() && parsed();
    return document ? markdownSections(document) : undefined;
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
  const text = (part?: () => TextViewDocument) => (
    <TextView
      testID={part ? undefined : props.testID}
      selectable
      markdown={part || parsed() ? undefined : markdown()}
      document={part ? part() : parsed()}
      options={options()}
      extensions={extensions()}
      renderCustom={renderCustom()}
      renderImage={renderImage()}
      onLinkPress={({ url, modifiers }) => props.onLinkPress?.(url, modifiers)}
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
  return (
    <>
      <If when={sections()} else={text()}>
        {(chunks) => (
          <View selectable testID={props.testID} class="w-full" style={{ gap: blockGap }}>
            <Each of={chunks()}>
              {(chunk) => {
                const section = untracked(chunk);
                if (!Array.isArray(section)) return text(() => section);
                return (
                  <VirtualRows each={section} keyExtractor="index" estimatedItemSize={480} gap={blockGap}>
                    {(part) => text(part)}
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
