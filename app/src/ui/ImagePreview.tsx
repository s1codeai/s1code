import { Image, Scroll, signal, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { Pressable } from "./Pressable";
import { ResultActions, ResultContext, type ReaderPage } from "./Result";
import { scrollbarTheme } from "./scrollbar";
import { Txt } from "./Txt";

type Dimensions = { width: number; height: number };

export function LargeImage(props: { src: string; name: string; area: Dimensions; onError?: () => void }) {
  const ratio = signal(1);
  const zoomed = signal(false);
  const fitted = () => ({
    width: Math.min(props.area.width, props.area.height * ratio()),
    height: Math.min(props.area.height, props.area.width / ratio()),
  });
  return (
    <Scroll scrollbar={scrollbarTheme} testID="result-subject" maximumZoomScale={4} centerContent
      style={zoomed() ? { width: props.area.width, height: props.area.height } : fitted()} contentStyle={fitted()}
      onScroll={({ zoomScale }) => zoomed.set(zoomScale > 1.001)}>
      <Image src={props.src} onError={props.onError} accessibilityLabel={props.name} role="image"
        onLoad={({ size }) => { if (size.height && size.width) ratio.set(size.width / size.height); }}
        class="h-full w-full object-contain" />
    </Scroll>
  );
}

export function ImagePreview(props: {
  src: string | null | undefined;
  name: string;
  testID: string;
  triggerID?: string;
  fill?: boolean;
  placeholder?: JSX.Element;
  unavailable?: string;
  download?: () => void;
  materialize?: () => Promise<string>;
  gallery?: () => { start: number; list: ReaderPage[] } | undefined;
  children: (src: () => string) => JSX.Element;
}) {
  const host = ResultContext();
  let trigger: ViewRef | undefined;
  const name = () => props.name || t("detail.image");
  const unavailable = () => <Txt size="small" tone="4">{props.unavailable || t("detail.imageUnavailable")}</Txt>;
  const render = (area: () => Dimensions) => (
    <If when={props.src} else={<If when={props.src === null}>{unavailable()}</If>}>
      {(src) => <LargeImage src={src()} name={name()} area={area()} />}
    </If>
  );
  return (
    <If when={props.src !== null} else={unavailable()}>
      <View class={props.fill ? "group relative h-full w-full" : "group relative max-w-full self-start"}>
        <Pressable
          label={t("attachment.preview", { name: name() })}
          shape={props.fill ? "media" : "line"}
          testID={props.triggerID ?? `${props.testID}-open`}
          buttonRef={button => { trigger = button; }}
          onPress={() => host?.open({ title: name(), testID: `${props.testID}-preview`, render, trigger, image: true, download: props.download, pages: props.gallery?.() })}
        >
          <If when={props.src} else={props.placeholder ?? <View class="h-full w-full rounded-(--radius-glyph) bg-surface-1" />}>
            {(src) => props.children(src)}
          </If>
        </Pressable>
        <If when={!props.triggerID}>
          <ResultActions testID={props.testID} title={name()} format="image" quoteText={props.src ? () => props.src ?? "" : undefined} materialize={props.materialize} download={props.download} preview={render} />
        </If>
      </View>
    </If>
  );
}
