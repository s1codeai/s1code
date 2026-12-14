import { computed, resource, signal, View, WebView, type JSX } from "nsh";
import { watch } from "../lib/reactive";
import { clampHeight, readHeight } from "./renderPage";

const UNAVAILABLE = "ERR_FEATURE_UNAVAILABLE_ON_PLATFORM";

export type RenderFrameProps = {
  document: string;
  label: string;
  height: number;
  fitHeight?: number;
  fallback: JSX.Element;
  testID?: string;
  scrollable?: boolean;
  onEmpty?: () => void;
};

export function RenderFrame(props: RenderFrameProps) {
  const engine = resource(() => WebView.available());
  const missing = signal(false);
  const measured = signal<number | null>(null);
  const document = computed(() => props.document);
  watch(document, () => measured.set(null));
  const accept = (data: string) => {
    const height = readHeight(data);
    if (height === null) return;
    if (height === 0 && props.onEmpty) {
      props.onEmpty();
      return;
    }
    measured.set(clampHeight(height, props.fitHeight));
  };
  const shown = () => !missing() && engine() === true;
  return (
    <If when={shown()} else={<If when={missing() || engine() === false}>{props.fallback}</If>}>
      <View testID={props.testID} class="w-full overflow-hidden" style={{ height: measured() ?? clampHeight(props.height) }}>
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
