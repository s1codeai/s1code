import { computed, Image, resource, signal, View, type Signal } from "nsh";
import { t } from "nsh/i18n";
import { isOnline } from "../../store/session";
import { attachmentImageRead } from "../../store/threads";
import type { AttachmentView } from "../../store/types";
import { draftAttachments } from "../../shared/drafts";
import { watch } from "../../lib/reactive";
import { ImagePreview } from "../../ui/ImagePreview";
import { FileIcon } from "../../ui/FileIcon";
import { IconButton } from "../../ui/IconButton";
import { Txt } from "../../ui/Txt";

type DraftItem = AttachmentView & { thumbnail: Signal<string | null | undefined> };

export function draftMedia(key: () => string | null | undefined) {
  return computed<DraftItem[]>((previous) => {
    const attachments = draftAttachments(key());
    if (previous && attachments.length === previous.length && attachments.every((item, i) => item.id === previous[i]?.id)) return previous;
    return attachments.map((item) => previous?.find((old) => old.id === item.id) ?? { ...item, thumbnail: signal<string | null>() });
  });
}

function PreviewableImage(props: {
  envId: string;
  threadId: string | null;
  attachment: AttachmentView;
  thumbnail?: DraftItem["thumbnail"];
  class: string;
  fit: "cover" | "contain";
  testID: string;
}) {
  const identity = computed(() => isOnline(props.envId) ? JSON.stringify([props.envId, props.threadId, props.attachment.id]) : null);
  const image = resource(identity, () => attachmentImageRead(props.envId, props.threadId, props.attachment.id).then((found) => found ?? null, () => null));
  const src = () => (!identity() || image.loading() ? props.thumbnail?.() : image());
  watch(image, (url) => { if (url !== undefined) props.thumbnail?.set(url); });
  return (
    <View class={`items-center justify-center overflow-hidden bg-surface-1 ${props.class}`}>
      <If when={src()} else={<If when={src() === null}><Txt size="small" tone="4">{t("detail.imageUnavailable")}</Txt></If>}>
        {(found) => (
          <ImagePreview name={props.attachment.name} src={found()} testID={props.testID} triggerID={props.testID} fill>
            <Image
              testID={`${props.testID}-image`}
              src={found()}
              role="image"
              accessibilityLabel={props.attachment.name}
              class="h-full w-full"
              style={{ objectFit: props.fit }}
            />
          </ImagePreview>
        )}
      </If>
    </View>
  );
}

export function InlineAttachment(props: { item: DraftItem }) {
  return (
    <View testID={`inline-attachment-${props.item.id}`} accessibilityLabel={props.item.name} class="mx-px h-[22px] max-w-[204px] flex-row items-center gap-1 rounded-(--radius-glyph) bg-surface-2 px-1.5">
      <If when={props.item.thumbnail()} else={<FileIcon path={props.item.name} size={14} />}>
        {(src) => <Image src={src()} role="image" accessibilityLabel={props.item.name} class="size-4 rounded-(--radius-glyph)" style={{ objectFit: "cover" }} />}
      </If>
      <Txt shrink middle lines={1} opticalCenter={false}>{props.item.name}</Txt>
    </View>
  );
}

export function DraftAttachments(props: { envId: string; items: DraftItem[]; testID: string; onRemove: (id: string) => void }) {
  return (
    <If when={props.items.length > 0}>
      <View testID={props.testID} class="w-full flex-row flex-wrap gap-2 px-3 pb-2">
        <Each of={props.items} key={(item) => item.id}>
          {(item) => (
            <View class="relative h-16" classList={{ "w-16": item().kind === "image" }}>
              <If when={item().kind === "image"} else={
                <View class="h-16 min-w-24 max-w-[160px] items-center justify-center gap-1 rounded-(--radius-box) border border-line-2 bg-surface-1 px-2">
                  <FileIcon path={item().name} />
                  <Txt size="small" lines={1} middle shrink>{item().name}</Txt>
                </View>
              }>
                <PreviewableImage
                  envId={props.envId}
                  threadId={null}
                  attachment={item()}
                  thumbnail={item().thumbnail}
                  class="size-16 rounded-(--radius-box) border border-line-2"
                  fit="cover"
                  testID={`${props.testID}-${item().id}`}
                />
              </If>
              <View class="absolute -right-1.5 -top-1.5 rounded-full bg-raised">
                <IconButton
                  icon="close"
                  size={20}
                  iconSize={14}
                  label={t("attachment.remove", { name: item().name })}
                  tip={false}
                  testID={`${props.testID}-${item().id}-remove`}
                  onPress={() => props.onRemove(item().id)}
                />
              </View>
            </View>
          )}
        </Each>
      </View>
    </If>
  );
}

export function MessageAttachments(props: { envId: string; threadId: string; attachments: AttachmentView[]; testID: string }) {
  const images = () => props.attachments.filter((item) => item.kind === "image");
  const files = () => props.attachments.filter((item) => item.kind !== "image");
  const single = () => images().length === 1;
  return (
    <View class="max-w-full items-end gap-1.5" classList={{ "w-[256px]": single() && files().length === 0 }} testID={props.testID}>
      <If when={images().length > 0}>
        <View classList={{ "w-[256px] max-w-full": single(), "max-w-[320px] flex-row flex-wrap justify-end gap-1.5": !single() }}>
          <Each of={images()} key={(item) => item.id}>
            {(item) => (
              <PreviewableImage
                envId={props.envId}
                threadId={props.threadId}
                attachment={item()}
                class={single() ? "aspect-[4/3] w-full rounded-(--radius-box)" : "h-[90px] w-[120px] rounded-(--radius-box)"}
                fit={single() ? "contain" : "cover"}
                testID={`${props.testID}-${item().id}`}
              />
            )}
          </Each>
        </View>
      </If>
      <If when={files().length > 0}>
        <View class="max-w-full flex-row flex-wrap justify-end gap-1.5">
          <Each of={files()} key={(item) => item.id}>
            {(item) => (
              <View class="h-7 flex-row items-center gap-1.5 rounded-full border border-line-2 bg-raised px-3">
                <Txt size="small" tone="4">{t("attachment.file")}</Txt>
                <Txt size="small" lines={1} shrink>{item().name}</Txt>
              </View>
            )}
          </Each>
        </View>
      </If>
    </View>
  );
}
