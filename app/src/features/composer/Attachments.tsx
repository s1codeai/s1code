import { computed, Image, signal, View, type JSX, type Signal } from "nsh";
import { t } from "nsh/i18n";
import { chatImage } from "../../store/images";
import type { AttachmentView, UploadView } from "../../store/types";
import { isUploading, retryUpload, uploadPercent, watchUploads } from "../../store/uploads";
import { draftAttachments, uploadFailure, type AttachmentRefusal } from "../../shared/drafts";
import { sustained, watch } from "../../lib/reactive";
import { ImagePreview } from "../../ui/ImagePreview";
import { Mention } from "../../ui/Mention";
import { FileIcon } from "../../ui/FileIcon";
import { Icon } from "../../ui/Icon";
import { IconButton } from "../../ui/IconButton";
import { Spinner } from "../../ui/motion";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";

const UPLOAD_DELAY_MS = 150;

type DraftItem = AttachmentView & { thumbnail: Signal<string | null | undefined> };

export function draftMedia(key: () => string | null | undefined) {
  return computed<DraftItem[]>((previous: DraftItem[] | undefined) => {
    const attachments = draftAttachments(key());
    if (previous && attachments.length === previous.length
      && attachments.every((item, i) => item.id === previous[i]?.id && item.offset === previous[i]?.offset)) return previous;
    return attachments.map((item) => {
      const old = previous?.find((entry) => entry.id === item.id);
      return { ...item, thumbnail: old?.thumbnail ?? signal<string | null>() };
    });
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
      <ImagePreview name={props.attachment.name} src={src()} testID={props.testID} triggerID={props.testID} fill>
        {(found) => (
          <Image
            testID={`${props.testID}-image`}
            src={found()}
            role="image"
            accessibilityLabel={props.attachment.name}
            class="h-full w-full"
            style={{ objectFit: props.fit }}
          />
        )}
      </ImagePreview>
      {props.children}
    </View>
  );
}

export function InlineAttachment(props: { item: DraftItem }) {
  const uploads = watchUploads(() => [props.item.id]);
  const upload = () => uploads()[props.item.id];
  const uploading = sustained(() => isUploading(upload()), UPLOAD_DELAY_MS);
  const percent = () => uploading() ? uploadPercent([upload()]) : null;
  const uploadID = () => `inline-upload-${props.item.id}`;
  return (
    <Mention
      kind="file" label={props.item.name} thumbnail={props.item.thumbnail()} place="composer"
      testID={`inline-attachment-${props.item.id}`}
      leading={uploading() && !percent() ? (
        <View testID={`${uploadID()}-waiting`} accessibilityLabel={t("attachment.uploading", { name: props.item.name })} class="size-4 items-center justify-center">
          <Spinner size={14} tone="2" />
        </View>
      ) : undefined}
    >
      <If when={percent()}>
        {(value) => (
          <View testID={`${uploadID()}-uploading`} accessibilityLabel={t("attachment.uploading", { name: props.item.name })} class="w-7 shrink-0 items-end">
            <Txt size="kbd" tone="3" tabular>{t("attachment.percent", { percent: value() })}</Txt>
          </View>
        )}
      </If>
      <If when={upload()?.stage === "failed"}>
        <Icon name="alert-circle" size={14} tone="warning" testID={`${uploadID()}-failed`} />
      </If>
    </Mention>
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
        onPress={props.upload.retryable ? () => retryUpload(props.item.id) : undefined}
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
        <View testID={props.testID} class="h-16 min-w-24 max-w-[160px] items-center justify-center gap-1 rounded-(--radius-box) border border-line-2 bg-surface-1 px-2">
          <If when={uploading()} else={<FileIcon path={props.item.name} />}>{progress()}</If>
          <View class="w-full flex-row justify-center">
            <Txt size="small" lines={1} middle shrink>{props.item.name}</Txt>
          </View>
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
            <View class="absolute inset-x-0 bottom-0 bg-raised/85 py-0.5 pointer-events-none">{progress()}</View>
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

function RefusedAttachment(props: { refusal: AttachmentRefusal; testID: string; onDismiss: () => void }) {
  return (
    <View class="relative h-16">
      <View testID={props.testID} role="image" accessibilityLabel={props.refusal.text()} tooltip={<Tip label={props.refusal.text()} placement="top" />}
        class="h-16 min-w-24 max-w-[160px] items-center justify-center gap-1 rounded-(--radius-box) border border-destructive/35 bg-surface-1 px-2">
        <Icon name="alert-circle" size={16} tone="destructive" />
        <Txt size="small" tone="3" lines={1} middle shrink>{props.refusal.name}</Txt>
      </View>
      <View class="absolute -right-1.5 -top-1.5 rounded-full bg-raised">
        <IconButton icon="close" size={20} iconSize={14} label={t("attachment.remove", { name: props.refusal.name })} tip={false}
          testID={`${props.testID}-dismiss`} onPress={props.onDismiss} />
      </View>
    </View>
  );
}

export function DraftAttachments(props: {
  envId: string;
  items: DraftItem[];
  refused: AttachmentRefusal[];
  testID: string;
  onRemove: (id: string) => void;
  onDismiss: (id: number) => void;
}) {
  const uploads = watchUploads(() => props.items.map((item) => item.id));
  return (
    <If when={props.items.length > 0 || props.refused.length > 0}>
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
        <Each of={props.refused} key={(refusal) => refusal.id}>
          {(refusal) => <RefusedAttachment refusal={refusal()} testID={`${props.testID}-refused`} onDismiss={() => props.onDismiss(refusal().id)} />}
        </Each>
      </View>
    </If>
  );
}

export function MessageAttachments(props: { envId: string; threadId: string; attachments: AttachmentView[]; selections?: boolean; testID: string }) {
  const images = () => props.attachments.filter((item) => item.kind === "image");
  const files = () => props.attachments.filter((item) => item.kind !== "image");
  const single = () => images().length === 1;
  const preview = () => {
    if (props.selections) return single() ? "aspect-[2/1] w-full rounded-(--radius-box)" : "h-14 w-[84px] rounded-(--radius-row)";
    return single() ? "aspect-[4/3] w-full rounded-(--radius-box)" : "h-[90px] w-[120px] rounded-(--radius-box)";
  };
  return (
    <View class="max-w-full items-end gap-1.5" classList={{
      "w-[256px]": single() && !props.selections && files().length === 0,
      "w-48": single() && props.selections && files().length === 0,
    }} testID={props.testID}>
      <If when={images().length > 0}>
        <View classList={{ "w-[256px] max-w-full": single(), "max-w-[320px] flex-row flex-wrap justify-end gap-1.5": !single() }}>
          <Each of={images()} key={(item) => item.id}>
            {(item) => (
              <PreviewableImage
                envId={props.envId}
                threadId={props.threadId}
                attachment={item()}
                class={preview()}
                fit={single() || props.selections ? "contain" : "cover"}
                testID={`${props.testID}-${item().id}`}
              />
            )}
          </Each>
        </View>
      </If>
      <If when={files().length > 0}>
        <View class="max-w-full flex-row flex-wrap justify-end gap-1">
          <Each of={files()} key={(item) => item.id}>
            {(item) => (
              <Mention kind="file" label={item().name} place="message" hint={{ label: item().name }} />
            )}
          </Each>
        </View>
      </If>
    </View>
  );
}
