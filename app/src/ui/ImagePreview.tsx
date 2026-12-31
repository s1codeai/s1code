import { Image, Scroll, signal, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { watch } from "../lib/reactive";
import { Pressable } from "./Pressable";
import { PageReady, ResultActions, ResultContext, type ReaderPage } from "./Result";
import { scrollbarTheme } from "./scrollbar";
import { SkeletonBar } from "./Skeleton";
import { steadyImage } from "./steadyImage";
import { Txt } from "./Txt";

type Dimensions = { width: number; height: number };

function Unavailable(props: { text?: string }) {
  return <Txt size="small" tone="4">{props.text || t("detail.imageUnavailable")}</Txt>;
}

export function LargeImage(props: { src: string | null | undefined; name: string; area: Dimensions; unavailable?: string; onError?: () => void }) {
  const ready = PageReady();
  const ratio = signal<number | null>(null);
  const zoomed = signal(false);
  const broken = signal<string | null>(null);
  const source = () => props.src && props.src === broken() ? null : props.src;
  const steady = steadyImage(() => props.name, source);
  const fitted = () => {
    const { width, height } = props.area;
    const shape = ratio() ?? width / height;
    return { width: Math.min(width, height * shape), height: Math.min(height, width / shape) };
  };
  watch(() => source() === null, (missing) => { if (missing) ready(); });
  return (
    <If when={source()} else={
      <If when={source() === null} else={<SkeletonBar class="h-3 w-24" />}><Unavailable text={props.unavailable} /></If>
    }>
      {(src) => (
        <Scroll scrollbar={scrollbarTheme} testID="result-subject" maximumZoomScale={4} centerContent
          style={zoomed() ? { width: props.area.width, height: props.area.height } : fitted()} contentStyle={fitted()}
          onScroll={({ zoomScale }) => zoomed.set(zoomScale > 1.001)}>
          <Image src={src()} placeholder={steady.placeholder()} accessibilityLabel={props.name} role="image"
            onError={() => { broken.set(src()); props.onError?.(); }}
            onLoad={({ size }) => {
              if (size.height && size.width) ratio.set(size.width / size.height);
              steady.done();
              ready();
            }}
            class="h-full w-full object-contain" />
        </Scroll>
      )}
    </If>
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
  const render = (area: () => Dimensions) => <LargeImage src={props.src} name={name()} area={area()} unavailable={props.unavailable} />;
  return (
    <If when={props.src !== null} else={<Unavailable text={props.unavailable} />}>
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
