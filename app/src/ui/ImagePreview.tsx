import { Image, signal, windowSize, type JSX } from "nsh";
import { t } from "nsh/i18n";
import { Dialog } from "./Dialog";
import { Pressable } from "./Pressable";

export function ImagePreview(props: {
  src: string;
  name: string;
  testID: string;
  triggerID?: string;
  fill?: boolean;
  children: JSX.Element;
}) {
  const open = signal(false);
  const name = () => props.name || t("detail.image");
  return (
    <>
      <Pressable
        label={t("attachment.preview", { name: name() })}
        shape={props.fill ? "media" : "line"}
        testID={props.triggerID ?? `${props.testID}-open`}
        onPress={() => open.set(true)}
      >
        {props.children}
      </Pressable>
      <If when={open()}>
        <Dialog open title={name()} dismissLabel={t("common.close")} size="canvas" testID={`${props.testID}-preview`} onOpenChange={open.set}>
          <Image
            src={props.src}
            role="image"
            accessibilityLabel={name()}
            class="w-full rounded-(--radius-box)"
            style={{ height: Math.max(120, Math.floor(windowSize().height * 0.7) - 120), objectFit: "contain" }}
          />
        </Dialog>
      </If>
    </>
  );
}
