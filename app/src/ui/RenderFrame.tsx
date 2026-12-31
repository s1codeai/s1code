import { cleanup, computed, context, resource, signal, View, WebView, type JSX } from "nsh";
import { watch } from "../lib/reactive";
import { clampHeight, readFrameQuote, readHeight, readWheel, SCROLL_SCRIPT } from "./renderPage";

const UNAVAILABLE = "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM";

export type RenderFrameProps = {
  document: string;
  label: string;
  height: number;
  fitHeight?: number;
  fill?: boolean;
  fallback: JSX.Element;
  testID?: string;
  scrollable?: boolean;
  onEmpty?: () => void;
  onHeight?: (height: number) => void;
  onHoverChange?: (hovered: boolean) => void;
  onQuoteChange?: (text: string | null) => void;
  onEscape?: () => void;
};

export const ScrollChain = context<((delta: number) => void) | null>(null);

export function AssetFrame(props: { url: string; name: string; html: boolean; onError: () => void }) {
  return (
    <WebView testID={props.html ? "file-html" : "file-pdf"} src={props.url} accessibilityLabel={props.name}
      class={`h-full w-full ${props.html ? "bg-on-material" : ""}`} allowNavigation={["127.0.0.1"]} incognito scrollable zoomable
      javaScriptEnabled={props.html} injectedJavaScriptBeforeContentLoaded={props.html ? SCROLL_SCRIPT : undefined} onError={props.onError} />
  );
}

export function RenderFrame(props: RenderFrameProps) {
  const chain = ScrollChain();
  const engine = resource(() => WebView.available());
  const missing = signal(false);
  const measured = signal<number | null>(null);
  const document = computed(() => props.document);
  watch(document, () => {
    measured.set(null);
    props.onHoverChange?.(false);
    props.onQuoteChange?.(null);
  });
  cleanup(() => props.onHoverChange?.(false));
  const accept = (data: string) => {
    if (data.length > 24_600) return;
    if (data === "s1-hover-in" || data === "s1-hover-out") {
      props.onHoverChange?.(data === "s1-hover-in");
      return;
    }
    if (data === "s1-escape") {
      props.onEscape?.();
      return;
    }
    const wheel = readWheel(data);
    if (wheel !== null) {
      chain?.(wheel);
      return;
    }
    const height = readHeight(data);
    if (height === null) {
      props.onQuoteChange?.(readFrameQuote(data));
      return;
    }
    if (height === 0 && props.onEmpty) {
      props.onEmpty();
      return;
    }
    const next = clampHeight(height, props.fitHeight);
    measured.set(next);
    props.onHeight?.(next);
  };
  const shown = () => !missing() && engine() === true;
  const height = () => (props.fill ? props.height : measured() ?? clampHeight(props.height, props.fitHeight));
  return (
    <If when={shown()} else={<If when={engine.loading()} else={props.fallback}><View style={{ height: height() }} /></If>}>
      <View testID={props.testID} class="w-full overflow-hidden" style={{ height: height() }}>
        <WebView
          html={document()}
          accessibilityLabel={props.label}
          javaScriptEnabled
          incognito
          allowNavigation={[]}
          scrollable={props.scrollable === true}
          style={{ flex: 1, opacity: measured() === null ? 0 : 1 }}
          onMessage={(event) => accept(event.data)}
          onError={(event) => {
            if (event.code === UNAVAILABLE) missing.set(true);
          }}
        />
      </View>
    </If>
  );
}
