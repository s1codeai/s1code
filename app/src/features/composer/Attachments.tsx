import { computed, Image, signal, View, type JSX, type Signal } from "nsh";
import { t } from "nsh/i18n";
import { chatImage } from "../../store/images";
import type { AttachmentView, UploadView } from "../../store/types";
import { isUploading, retryUpload, uploadPercent, watchUploads } from "../../store/uploads";
import { draftAttachments, uploadFailure } from "../../shared/drafts";
import { sustained, watch } from "../../lib/reactive";
import { ImagePreview } from "../../ui/ImagePreview";
import { FileIcon } from "../../ui/FileIcon";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Spinner } from "../../ui/motion";
import { showToast } from "../../ui/Toast";
import { Txt } from "../../ui/Txt";

const UPLOAD_DELAY_MS = 150;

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
  children?: JSX.Element;
}) {
  const { src: image } = chatImage(() => ({
    kind: "attachment", envId: props.envId, threadId: props.threadId, id: props.attachment.id,
  }));
  const src = () => {
    const url = image();
    return url === undefined ? props.thumbnail?.() : url;
  };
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
      {props.children}
    </View>
  );
}

export function InlineAttachment(props: { item: DraftItem }) {
  const uploads = watchUploads(() => [props.item.id]);
  const upload = () => uploads()[props.item.id];
  const uploading = sustained(() => isUploading(upload()), UPLOAD_DELAY_MS);
  const percent = () => uploading() ? uploadPercent([upload()]) : null;
  const testID = () => `inline-attachment-${props.item.id}`;
  return (
    <View testID={testID()} accessibilityLabel={props.item.name} class="mx-px h-[22px] max-w-[240px] flex-row items-center gap-1 rounded-(--radius-glyph) bg-surface-2 px-1.5">
      <If when={uploading() && !percent()} else={
        <If when={props.item.thumbnail()} else={<FileIcon path={props.item.name} size={14} />}>
          {(src) => <Image src={src()} role="image" accessibilityLabel={props.item.name} class="size-4 rounded-(--radius-glyph)" style={{ objectFit: "cover" }} />}
        </If>
      }>
        <View testID={`${testID()}-waiting`} accessibilityLabel={t("attachment.uploading", { name: props.item.name })} class="size-4 items-center justify-center">
          <Spinner size={14} tone="2" />
        </View>
      </If>
      <Txt shrink middle lines={1} opticalCenter={false}>{props.item.name}</Txt>
      <If when={percent()}>
        {(value) => (
          <View testID={`${testID()}-uploading`} accessibilityLabel={t("attachment.uploading", { name: props.item.name })} class="w-7 shrink-0 items-end">
            <Txt size="kbd" tone="3" tabular>{t("attachment.percent", { percent: value() })}</Txt>
          </View>
        )}
      </If>
      <If when={upload()?.stage === "failed"}>
        <Icon name="alert-circle" size={14} tone="warning" testID={`${testID()}-failed`} />
      </If>
    </View>
  );
}

function UploadProgress(props: { name: string; upload: UploadView | undefined; testID: string }) {
  return (
    <View testID={`${props.testID}-uploading`} accessibilityLabel={t("attachment.uploading", { name: props.name })} class="h-4 items-center justify-center">
      <If when={uploadPercent([props.upload])} else={<Spinner size={14} tone="2" />}>
        {(percent) => <Txt size="kbd" tone="1" tabular>{t("attachment.percent", { percent: percent() })}</Txt>}
      </If>
    </View>
  );
}

function UploadFailure(props: { item: DraftItem; upload: UploadView; testID: string }) {
  const reason = () => uploadFailure(props.upload, props.item.name);
  return (
    <View class="absolute -bottom-1.5 -left-1.5 rounded-full bg-raised">
      <IconButton
        icon={props.upload.retryable ? "refresh" : "alert-circle"}
        size={20}
        iconSize={14}
        tone="warning"
        label={props.upload.retryable ? t("attachment.retry", { name: props.item.name }) : reason()}
        tip={{ detail: props.upload.retryable ? reason() : undefined, placement: "top" }}
        testID={`${props.testID}-retry`}
        onPress={() => (props.upload.retryable ? retryUpload(props.item.id) : showToast(reason, { tone: "error" }))}
      />
    </View>
  );
}

function DraftAttachment(props: { envId: string; item: DraftItem; upload: UploadView | undefined; testID: string; onRemove: () => void }) {
  const uploading = sustained(() => isUploading(props.upload), UPLOAD_DELAY_MS);
  const progress = () => <UploadProgress name={props.item.name} upload={props.upload} testID={props.testID} />;
  return (
    <View class="relative h-16" classList={{ "w-16": props.item.kind === "image" }}>
      <If when={props.item.kind === "image"} else={
        <View class="h-16 min-w-24 max-w-[160px] items-center justify-center gap-1 rounded-(--radius-box) border border-line-2 bg-surface-1 px-2">
          <If when={uploading()} else={<FileIcon path={props.item.name} />}>{progress()}</If>
          <Txt size="small" lines={1} middle shrink>{props.item.name}</Txt>
        </View>
      }>
        <PreviewableImage
          envId={props.envId}
          threadId={null}
          attachment={props.item}
          thumbnail={props.item.thumbnail}
          class="size-16 rounded-(--radius-box) border border-line-2"
          fit="cover"
          testID={props.testID}
        >
          <If when={uploading()}>
            <View class="absolute inset-x-0 bottom-0 bg-raised/85 py-0.5" style={{ pointerEvents: "none" }}>{progress()}</View>
          </If>
        </PreviewableImage>
      </If>
      <If when={props.upload?.stage === "failed" ? props.upload : undefined}>
        {(upload) => <UploadFailure item={props.item} upload={upload()} testID={props.testID} />}
      </If>
      <View class="absolute -right-1.5 -top-1.5 rounded-full bg-raised">
        <IconButton
          icon="close"
          size={20}
          iconSize={14}
          label={t("attachment.remove", { name: props.item.name })}
          tip={false}
          testID={`${props.testID}-remove`}
          onPress={props.onRemove}
        />
      </View>
    </View>
  );
}

export function DraftAttachments(props: { envId: string; items: DraftItem[]; testID: string; onRemove: (id: string) => void }) {
  const uploads = watchUploads(() => props.items.map((item) => item.id));
  return (
    <If when={props.items.length > 0}>
      <View testID={props.testID} class="w-full flex-row flex-wrap gap-2 px-3 pb-2">
        <Each of={props.items} key={(item) => item.id}>
          {(item) => (
            <DraftAttachment
              envId={props.envId}
              item={item()}
              upload={uploads()[item().id]}
              testID={`${props.testID}-${item().id}`}
              onRemove={() => props.onRemove(item().id)}
            />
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
                <FileIcon path={item().name} size={14} />
                <Txt size="small" lines={1} shrink>{item().name}</Txt>
              </View>
            )}
          </Each>
        </View>
      </If>
    </View>
  );
}
