import { Image, Scroll, signal, View, type JSX, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { Pressable } from "./Pressable";
import { ResultActions, ResultContext } from "./Result";
import { scrollbarTheme } from "./scrollbar";

type Dimensions = { width: number; height: number };

function LargeImage(props: { src: string; name: string; area: Dimensions }) {
  const ratio = signal(1);
  return (
    <Scroll scrollbar={scrollbarTheme} testID="result-subject" maximumZoomScale={4} centerContent style={{
      width: Math.min(props.area.width, props.area.height * ratio()),
      height: Math.min(props.area.height, props.area.width / ratio()),
    }}>
      <Image src={props.src} accessibilityLabel={props.name} role="image"
        onLoad={({ size }) => { if (size.height && size.width) ratio.set(size.width / size.height); }}
        class="w-full" style={{ aspectRatio: ratio(), objectFit: "contain" }} />
    </Scroll>
  );
}

export function ImagePreview(props: {
  src: string;
  name: string;
  testID: string;
  triggerID?: string;
  fill?: boolean;
  children: JSX.Element;
}) {
  const host = ResultContext();
  let trigger: ViewRef | undefined;
  const name = () => props.name || t("detail.image");
  const render = (area: () => Dimensions) => <LargeImage src={props.src} name={name()} area={area()} />;
  return (
    <View class={props.fill ? "group relative h-full w-full" : "group relative max-w-full self-start"}>
      <Pressable
        label={t("attachment.preview", { name: name() })}
        shape={props.fill ? "media" : "line"}
        testID={props.triggerID ?? `${props.testID}-open`}
        buttonRef={button => { trigger = button; }}
        onPress={() => host?.open({ title: name(), testID: `${props.testID}-preview`, render, trigger, image: true })}
      >
        {props.children}
      </Pressable>
      <If when={!props.triggerID}>
        <ResultActions testID={props.testID} title={name()} format="image" quoteText={() => props.src} preview={render} />
      </If>
    </View>
  );
}
