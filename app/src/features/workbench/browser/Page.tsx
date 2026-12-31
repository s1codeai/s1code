import { computed, platform, resource, signal, View, WebView, type WebViewRef } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../../../lib/reactive";
import { annotationColors } from "../../../ui/Annotation";
import { safariVersion } from "../../../store/browser";
import type { BrowserPoint } from "../../../store/types";
import { SCROLL_SCRIPT } from "../../../ui/renderPage";
import { preload } from "./inject";
import { NoteEditor } from "./NoteEditor";
import type { Notes } from "./picking";
import type { BrowserNote } from "./state";
import { fit, sameDocument, type BrowserFeed, type BrowserLog, type Size } from "./surface";
import { browserIdentity } from "./userAgent";

function point(value: unknown): value is BrowserPoint {
  return !!value && typeof value === "object" && "x" in value && "y" in value &&
    typeof value.x === "number" && typeof value.y === "number" && Number.isFinite(value.x) && Number.isFinite(value.y);
}

function log(value: unknown): value is BrowserLog {
  return !!value && typeof value === "object" && "kind" in value && "text" in value &&
    (value.kind === "console" || value.kind === "error" || value.kind === "network" || value.kind === "warning") &&
    typeof value.text === "string" && value.text.length <= 768;
}

function accept(feed: BrowserFeed, notes: Notes | undefined, raw: string) {
  if (raw.length > 128_000) return;
  let message: unknown;
  try { message = JSON.parse(raw); } catch { return; }
  if (!message || typeof message !== "object" || !("type" in message)) return;
  if (message.type === "history" && feed.ready()) {
    const state = sameDocument(feed.physical(), feed.page(), message);
    if (state) feed.update(state);
    return;
  }
  if (message.type === "logs" && "lines" in message && Array.isArray(message.lines)) {
    feed.logs.set(message.lines.slice(-100).filter(log));
  }
  if (message.type === "revise" && "index" in message && typeof message.index === "number" && Number.isSafeInteger(message.index)) {
    notes?.revise(message.index);
  }
  if (!notes?.active()) return;
  if (message.type === "scroll" && point(message)) feed.scroll.set({ x: message.x, y: message.y });
  if (message.type === "bypass" && "value" in message && typeof message.value === "boolean") notes.bypass.set(message.value);
  if (message.type === "escape" && !notes.draft().edit) notes.toggle();
  if (message.type === "selection" && "point" in message && point(message.point) && "hit" in message &&
    "width" in message && typeof message.width === "number" && "height" in message && typeof message.height === "number" &&
    message.width > 0 && message.width <= 16384 && message.height > 0 && message.height <= 16384) {
    notes.select(message.point, message.width, message.height, JSON.stringify(message.hit));
  }
}

function pins(notes: Notes | undefined, document: number) {
  const draft = notes?.draft();
  if (!draft) return [];
  const select = (note: BrowserNote, index: number, edit: boolean) => note.marks.flatMap((mark, i) => {
    const { rect, scroll, fixed } = mark.hit;
    if (!rect || mark.document !== document) return [];
    const label = note.marks.length === 1 ? String(index + 1) : `${index + 1}.${i + 1}`;
    return [{ rect, sx: scroll?.x ?? 0, sy: scroll?.y ?? 0, fixed, x: mark.point.x, y: mark.point.y,
      label, tint: mark.tint, index, edit }];
  });
  return [
    ...draft.pending.flatMap((note, i) => i === draft.edit?.index ? [] : select(note, i, false)),
    ...(draft.edit ? select(draft.edit, draft.edit.index ?? draft.pending.length, true) : []),
  ];
}

const devices = {
  phone: { width: 390, height: 844 },
  tablet: { width: 768, height: 1024 },
  desktop: { width: 1440, height: 900 },
};

function BrowserView(props: { feed: BrowserFeed; notes?: Notes }) {
  const { feed, notes } = props;
  const node = signal<WebViewRef>();
  const identify = browserIdentity[platform.os];
  const agent = identify ? resource(node, async (web) => {
    try {
      if (!await WebView.evaluateAvailable()) return null;
      const [{ value }, version] = await Promise.all([
        web.evaluate("navigator.userAgent", { timeout: 2500 }),
        platform.os === "macos" ? safariVersion() : platform.version,
      ]);
      return typeof value === "string" ? identify(value, version) ?? null : null;
    } catch (error) {
      console.warn("Could not read the native browser identity", error);
      return null;
    }
  }) : () => null;
  const ready = computed(() => agent() !== undefined);
  watch(() => ready() && node(), (web) => {
    if (!web) return;
    feed.view.set(web);
    return () => feed.view.set(undefined);
  });
  return (
    <WebView testID="browser-surface" class="h-full w-full bg-background" ref={node.set}
      accessibilityLabel={t("browser.title")} userAgent={agent() ?? undefined} src={ready() ? feed.source()?.url : undefined}
      allowNavigation={["*"]} incognito={feed.pane.incognito} zoomable javaScriptEnabled scrollable
      desktop={{ allowsBackForwardNavigationGestures: true }}
      injectedJavaScriptBeforeContentLoaded={preload(feed.source()?.routes ?? null) + (feed.pane.asset ? `;${SCROLL_SCRIPT}` : "")}
      onNavigationStateChange={feed.update} onLoadStart={feed.start}
      onLoad={event => { feed.update(event); feed.patch({ loading: false }); }}
      onError={({ code }) => { feed.patch({ loading: false }); feed.issue.set(code === "ERR_ACCESS_DENIED" ? "browserBlocked" : "browserFailed"); }}
      onMessage={({ data }) => accept(feed, notes, data)} />
  );
}

export function Page(props: { feed: BrowserFeed; notes?: Notes }) {
  const { feed, notes } = props;
  const area = signal<Size>({ width: 0, height: 0 });
  const frame = computed(() => {
    const viewport = feed.page().viewport;
    if (viewport === "fill" || !notes) return { x: 0, y: 0, ...area() };
    return fit(area(), devices[viewport], 10);
  });
  const scale = () => {
    const viewport = feed.page().viewport;
    const fitWidth = viewport === "fill" || !notes ? 1 : frame().width / devices[viewport].width;
    return Math.max(1, Math.round(feed.page().zoom * fitWidth));
  };
  const style = computed(() => feed.ready() && feed.view() ? [feed.page().document, scale(), feed.page().appearance].join("/") : null);
  watch(style, (active) => { if (active) void feed.configure(scale(), feed.page().appearance); });
  watch(() => {
    if (!feed.view() || !feed.ready()) return;
    return { picking: !!notes?.active(), marks: pins(notes, feed.page().document), hovered: notes?.highlighted(),
      colors: annotationColors(), routes: feed.routes() };
  }, (state) => { if (state) feed.inject("update", state); });
  return (
    <View class="relative min-h-0 min-w-0 flex-1 overflow-hidden bg-surface-1" onLayout={({ bounds }) => { if (bounds.size.width) area.set(bounds.size); }}>
      <If when={!!feed.source()}>
        <View class="absolute overflow-hidden bg-background"
          style={{ left: frame().x, top: frame().y, width: frame().width, height: frame().height }}>
          <BrowserView feed={feed} notes={notes} />
        </View>
      </If>
      {notes && <NoteEditor notes={notes} feed={feed} area={area()} frame={frame()} />}
    </View>
  );
}
