import { computed, Image, signal, View, type JSX, type Signal, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { assetResource, fileKind, type AttachmentSubject } from "../../store/assets";
import { chatImage } from "../../store/images";
import type { AttachmentView, UploadView } from "../../store/types";
import { isUploading, retryUpload, uploadPercent, watchUploads } from "../../store/uploads";
import { draftAttachments, uploadFailure, type AttachmentRefusal } from "../../shared/drafts";
import { sustained, watch } from "../../lib/reactive";
import { AudioPreview, mediaTime } from "../../ui/AudioPreview";
import { control, corner } from "../../ui/control";
import { failureSlot } from "../../ui/failure";
import { Pressable } from "../../ui/Pressable";
import { ResultContext } from "../../ui/Result";
import { Skeleton, SkeletonBar } from "../../ui/Skeleton";
import { DownloadButton, downloadFile, fileGallery, openFile, typeSize } from "../thread/openFile";
import { FileMenu } from "../workbench/FileItems";
import { ImagePreview } from "../../ui/ImagePreview";
import { Mention } from "../../ui/Mention";
import { FileIcon } from "../../ui/FileIcon";
import { Icon } from "../../ui/Icon";
import { CornerBadge, MicroButton } from "../../ui/IconButton";
import { Spinner } from "../../ui/motion";
import { Tip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { VideoStill } from "../../ui/VideoStill";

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
  sent?: { url: string; subject: AttachmentSubject; gallery: AttachmentSubject[]; onError: () => void };
  class: string;
  fit: "cover" | "contain";
  testID: string;
  children?: JSX.Element;
}) {
  const { src: image } = chatImage(() => props.sent?.url ?? ({
    kind: "attachment", envId: props.envId, threadId: props.threadId, id: props.attachment.id,
  }));
  const src = () => {
    const url = image();
    return url === undefined ? props.thumbnail?.() : url;
  };
  watch(image, (url) => { if (url !== undefined) props.thumbnail?.set(url); });
  return (
    <View class={`items-center justify-center overflow-hidden bg-surface-1 ${props.class}`}>
      <ImagePreview name={props.attachment.name} src={src()} testID={props.testID} triggerID={props.testID} fill
        download={props.sent ? () => { if (props.sent) void downloadFile(props.sent.subject); } : undefined}
        gallery={() => props.sent && fileGallery(props.sent.subject, props.sent.gallery)}>
        {(found) => (
          <Image
            testID={`${props.testID}-image`}
            src={found()}
            onError={props.sent?.onError}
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
  const waiting = computed(() => uploading() && !percent());
  const uploadID = () => `inline-upload-${props.item.id}`;
  return (
    <Mention
      kind="file" label={props.item.name} thumbnail={props.item.thumbnail()} place="composer"
      testID={`inline-attachment-${props.item.id}`}
      leading={waiting() ? (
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
    <CornerBadge place="bottom">
      <If when={props.upload.retryable} else={
        <View testID={`${props.testID}-retry`} role="image" accessibilityLabel={reason()} tooltip={<Tip label={reason()} placement="top" />}>
          <Icon name="alert-circle" size={16} tone="warning" />
        </View>
      }>
        <MicroButton
          icon="refresh"
          round
          tone="warning"
          label={t("attachment.retry", { name: props.item.name })}
          tip={{ detail: reason(), placement: "top" }}
          testID={`${props.testID}-retry`}
          onPress={() => retryUpload(props.item.id)}
        />
      </If>
    </CornerBadge>
  );
}

function DraftAttachment(props: { envId: string; item: DraftItem; upload: UploadView | undefined; testID: string; onRemove: () => void }) {
  const uploading = sustained(() => isUploading(props.upload), UPLOAD_DELAY_MS);
  const progress = () => <UploadProgress name={props.item.name} upload={props.upload} testID={props.testID} />;
  return (
    <View class="relative h-16" classList={{ "w-16": props.item.kind === "image" }}>
      <If when={props.item.kind === "image"} else={
        <View testID={props.testID} class={`h-16 min-w-24 max-w-40 items-center justify-center gap-1 border border-line-2 bg-surface-1 px-2 ${corner.box}`}>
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
          class={`size-16 border border-line-2 ${corner.box}`}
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
      <CornerBadge place="top">
        <MicroButton
          icon="close"
          round
          label={t("attachment.remove", { name: props.item.name })}
          tip={false}
          testID={`${props.testID}-remove`}
          onPress={props.onRemove}
        />
      </CornerBadge>
    </View>
  );
}

function RefusedAttachment(props: { refusal: AttachmentRefusal; testID: string; onDismiss: () => void }) {
  return (
    <View class="relative h-16">
      <View testID={props.testID} role="image" accessibilityLabel={props.refusal.text()} tooltip={<Tip label={props.refusal.text()} placement="top" />}
        class={`h-16 min-w-24 max-w-40 items-center justify-center gap-1 border border-destructive/35 bg-surface-1 px-2 ${corner.box}`}>
        <Icon name="alert-circle" size={16} tone="destructive" />
        <Txt size="small" tone="3" lines={1} middle shrink>{props.refusal.name}</Txt>
      </View>
      <CornerBadge place="top">
        <MicroButton icon="close" round label={t("attachment.remove", { name: props.refusal.name })} tip={false}
          testID={`${props.testID}-dismiss`} onPress={props.onDismiss} />
      </CornerBadge>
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

function FileCard(props: { file: AttachmentView }) {
  return (
    <View class="h-full w-full items-center justify-center gap-1 px-2">
      <FileIcon path={props.file.name} size={24} />
      <View class="w-full flex-row justify-center">
        <Txt size="small" shrink lines={1} middle>{props.file.name}</Txt>
      </View>
      <Txt size="kbd" tone="4" tabular lines={1}>{typeSize(props.file.name, props.file.sizeBytes, props.file.mimeType)}</Txt>
    </View>
  );
}

function VideoTile(props: { place: string; url: string; onError: () => void }) {
  return (
    <View class="relative h-full w-full items-center justify-center pointer-events-none">
      <VideoStill place={props.place} src={props.url} onError={props.onError}>
        {(duration) => (
          <View class="absolute inset-0 items-center justify-center">
            <View class={`items-center justify-center bg-black/50 pl-0.5 ${control[36].square} ${corner.round}`}>
              <Icon name="play" size={18} tone="on-material" />
            </View>
            <If when={duration() !== undefined}>
              <View class={`absolute bottom-1.5 right-1.5 justify-center bg-black/55 px-1.5 ${control[20].height} ${control[20].corner}`}>
                <Txt size="kbd" tone="on-material" tabular>{mediaTime(duration() ?? 0)}</Txt>
              </View>
            </If>
          </View>
        )}
      </VideoStill>
    </View>
  );
}

function MessageTile(props: { subject: AttachmentSubject; gallery: AttachmentSubject[]; single: boolean; selections?: boolean; testID: string }) {
  const host = ResultContext();
  const file = () => props.subject.attachment;
  const kind = computed(() => fileKind(props.subject));
  const asset = assetResource(() => props.subject);
  const pending = chatImage(() => asset.local() && file().kind === "image" && !asset.value()
    ? { kind: "attachment", envId: props.subject.envId, threadId: props.subject.threadId, id: file().id }
    : null);
  const shown = () => asset.value()?.url ?? pending.src();
  const broken = signal<string>();
  const failure = failureSlot();
  const failed = () => (!shown() && asset.value() === null) || (!!broken() && broken() === shown());
  const mark = () => failed() || (asset.offline() && !shown());
  const detail = () => asset.offline() ? t("files.offline") : t("files.readFailed");
  const hovered = signal(false);
  const label = () => t("files.preview", { name: file().name });
  const size = () => {
    if (kind() === "audio") return "h-22.5 w-68 max-w-full";
    if (props.single) return props.selections ? "aspect-[2/1] w-full" : "aspect-[4/3] w-full";
    return props.selections ? "h-14 w-21" : "h-22.5 w-30";
  };
  let trigger: ViewRef | undefined;
  const open = () => {
    if (asset.offline() && !shown()) return;
    if (failed()) {
      broken.set(undefined);
      asset.retry();
      return;
    }
    openFile({ host, subject: props.subject, gallery: props.gallery, testID: props.testID, trigger });
  };
  const card = (url?: string) => (
    <Pressable shape="media" testID={props.testID} label={label()} onPress={open} buttonRef={(button) => { trigger = button; }}>
      <If when={url && kind() === "video" ? url : null} else={<FileCard file={file()} />}>
        {(src) => <VideoTile place={props.testID} url={src()} onError={() => broken.set(src())} />}
      </If>
    </Pressable>
  );
  const content = (url: string) => {
    const onError = () => broken.set(url);
    switch (kind()) {
      case "image":
        return <PreviewableImage envId={props.subject.envId} threadId={props.subject.threadId} attachment={file()} class="h-full w-full"
          testID={props.testID} fit={props.single || props.selections ? "contain" : "cover"}
          sent={{ url, subject: props.subject, gallery: props.gallery, onError }} />;
      case "audio":
        return <AudioPreview testID={props.testID} url={url} name={file().name} onOpen={open} onError={onError} />;
      case "video":
      case "pdf":
      case "html":
      case "mermaid":
      case "model":
      case "text":
      case "file":
        return card(url);
    }
  };
  return (
    <FileMenu subject={props.subject} failure={failure} open={open} trigger={
      <View testID={`${props.testID}-tile`} class={`group relative shrink-0 items-center justify-center overflow-hidden bg-surface-2 shadow-sm ${corner.box} ${size()}`}
        onMouseEnter={() => hovered.set(true)} onMouseLeave={() => hovered.set(false)}
        tooltip={<Tip label={file().name} detail={mark() ? detail() : undefined} />}>
        <If when={!mark()} else={card()}>
          <If when={shown()} else={<Skeleton class="h-full w-full items-center justify-center"><SkeletonBar class="h-3 w-3/5" /></Skeleton>}>
            {(value) => <Each of={[value()]} key={(url) => url}>{(url) => content(url())}</Each>}
          </If>
        </If>
        <If when={hovered() || failure.text() || mark()}>
          <CornerBadge place="inset">
            <If when={hovered() || failure.text()} else={
              <Icon name={asset.offline() ? "cloud" : "alert-circle"} size={14} tone={asset.offline() ? "3" : "warning"}
                testID={`${props.testID}-${asset.offline() ? "offline" : "failed"}`} />
            }>
              <DownloadButton corner testID={`${props.testID}-download`} subject={props.subject} failure={failure} />
            </If>
          </CornerBadge>
        </If>
      </View>
    } />
  );
}

export function MessageAttachments(props: { envId: string; threadId: string; attachments: AttachmentView[]; selections?: boolean; testID: string }) {
  const subjects = computed(() => props.attachments.map((attachment): AttachmentSubject => ({
    kind: "attachment", envId: props.envId, threadId: props.threadId, attachment,
  })));
  const single = () => {
    const [only] = subjects();
    return subjects().length === 1 && !!only && fileKind(only) === "image";
  };
  return (
    <View class="max-w-full items-end" classList={{
      "w-64": single() && !props.selections, "w-48": single() && !!props.selections,
    }} testID={props.testID}>
      <View classList={{ "w-full": single(), "max-w-full flex-row flex-wrap justify-end gap-1.5": !single() }}>
        <Each of={subjects()} key={(subject) => subject.attachment.id}>
          {(subject) => <MessageTile subject={subject()} gallery={subjects()} single={single()} selections={props.selections}
            testID={`${props.testID}-${subject().attachment.id}`} />}
        </Each>
      </View>
    </View>
  );
}
