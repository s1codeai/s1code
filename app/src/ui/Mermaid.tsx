import { colorScheme, resource, signal, View, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { rememberRecent } from "../lib/collections";
import { nearView } from "../lib/near";
import mermaidUrl from "../../assets/mermaid/mermaid.min.txt?url";
import { dismissResult, framePointer, ResultFrame } from "./Result";
import { IconButton } from "./IconButton";
import { RenderFrame } from "./RenderFrame";
import { mermaidDocument } from "./renderPage";
import { well } from "./styles";

export const MERMAID = "mermaid";

const DIAGRAM_HEIGHT = 160;
const heights = new Map<string, number>();

let library: Promise<string> | undefined;

function mermaidLibrary(): Promise<string> {
  const loading = library ?? fetch(mermaidUrl).then((response) => {
    if (!response.ok) throw new Error(`mermaid library: HTTP ${response.status}`);
    return response.text();
  });
  library = loading;
  loading.catch(() => {
    if (library === loading) library = undefined;
  });
  return loading;
}

export function MermaidBlock(props: { code: string; streaming: boolean; codeView: (code: string) => JSX.Element }) {
  const showCode = signal(false);
  const { near, ref, onLayout } = nearView();
  const pointer = framePointer();
  const failed = signal<string | null>(null);
  const ready = () => !props.streaming && props.code.trim() !== "" && failed() !== props.code;
  const diagram = () => ready() && !showCode();
  const loaded = resource(() => ready() && near(), () => mermaidLibrary());
  const source = () => (loaded.error() === undefined ? loaded() : undefined);
  const height = () => heights.get(props.code) ?? DIAGRAM_HEIGHT;
  const page = (fill: boolean) => {
    const text = source();
    return text === undefined ? null : mermaidDocument(props.code, text, colorScheme(), fill);
  };
  const fail = () => {
    failed.set(props.code);
  };
  const code = () => props.codeView(props.code);
  const enlarged = (size: () => { height: number }) => (
    <If when={page(true)}>
      {(document) => (
        <RenderFrame
          testID="mermaid-enlarged"
          document={document()}
          label={t("render.diagram")}
          height={size().height}
          fitHeight={size().height}
          scrollable
          onEscape={dismissResult}
          fallback={code()}
          onEmpty={fail}
        />
      )}
    </If>
  );
  return (
    <ResultFrame testID="mermaid" frameID="mermaid-block" class="my-1 w-full" title={t("render.diagram")} format="mermaid" text={() => props.code}
      pinned={pointer.hovered()} shown={!props.streaming} preview={diagram() && source() ? enlarged : code}
      buttons={
        <If when={ready() && loaded.error() === undefined}>
          <IconButton size="small" icon={showCode() ? "file-tree" : "code"}
            label={showCode() ? t("render.showDiagram") : t("render.showCode")}
            testID="mermaid-toggle" onPress={() => showCode.update(shown => !shown)} />
        </If>
      }>
      <View class="w-full" ref={ref} onLayout={onLayout}>
        <If when={diagram() && loaded.error() === undefined} else={<View testID="mermaid-code">{code()}</View>}>
          <View class={`w-full overflow-hidden ${well}`}>
            <If when={page(false)} else={<View testID="mermaid-loading" style={{ height: height() }} />}>
              {(document) => (
                <RenderFrame
                  testID="mermaid-diagram"
                  onHoverChange={pointer.change}
                  document={document()}
                  label={t("render.diagram")}
                  height={height()}
                  onHeight={(value) => rememberRecent(heights, props.code, value, 200)}
                  fallback={<View testID="mermaid-code">{code()}</View>}
                  onEmpty={fail}
                />
              )}
            </If>
          </View>
        </If>
      </View>
    </ResultFrame>
  );
}
