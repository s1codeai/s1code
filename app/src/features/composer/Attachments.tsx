import { Image, resource, signal, View } from "nsh";
import { t } from "nsh/i18n";
import { isOnline } from "../../store/session";
import { attachmentImageRead } from "../../store/threads";
import type { AttachmentView } from "../../store/types";
import { draftAttachments, removeDraftAttachment } from "../../shared/drafts";
import { Dialog } from "../../ui/Dialog";
import { IconButton } from "../../ui/IconButton";
import { Pressable } from "../../ui/Pressable";
import { Txt } from "../../ui/Txt";

type ImageSource = { envId: string; threadId: string | null; attachment: AttachmentView };

function AttachmentImage(props: ImageSource & { class: string; fit: "cover" | "contain"; testID?: string }) {
  const image = resource(
    () => (isOnline(props.envId) ? { envId: props.envId, threadId: props.threadId, id: props.attachment.id } : null),
    ({ envId, threadId, id }) => attachmentImageRead(envId, threadId, id).then((found) => found ?? null, () => null),
  );
  const src = () => (image.loading() ? undefined : image());
  return (
    <View class={`items-center justify-center overflow-hidden bg-surface-1 ${props.class}`}>
      <If when={src()} else={<If when={src() === null}><Txt size="small" tone="4">{t("detail.imageUnavailable")}</Txt></If>}>
        {(found) => (
          <Image
            testID={props.testID}
            src={found()}
            role="image"
            accessibilityLabel={props.attachment.name}
            class="h-full w-full"
            style={{ objectFit: props.fit }}
          />
        )}
      </If>
    </View>
  );
}

function PreviewableImage(props: ImageSource & { class: string; fit: "cover" | "contain"; testID: string }) {
  const open = signal(false);
  return (
    <>
      <Pressable label={t("attachment.preview", { name: props.attachment.name })} shape="inline" testID={props.testID} onPress={() => open.set(true)}>
        <AttachmentImage {...props} testID={`${props.testID}-image`} />
      </Pressable>
      <Dialog open={open()} title={props.attachment.name} dismissLabel={t("common.close")} size="wide" testID={`${props.testID}-preview`} onOpenChange={open.set}>
        <AttachmentImage envId={props.envId} threadId={props.threadId} attachment={props.attachment} class="h-[360px] w-full rounded-(--radius-box)" fit="contain" />
      </Dialog>
    </>
  );
}

export function DraftAttachments(props: { envId: string; attachKey: string; testID: string }) {
  const items = () => draftAttachments(props.attachKey);
  return (
    <If when={items().length > 0}>
      <View testID={props.testID} class="w-full flex-row flex-wrap gap-2 px-3 pb-2">
        <Each of={items()} key={(item) => item.id}>
          {(item) => (
            <View class="relative size-16">
              <PreviewableImage
                envId={props.envId}
                threadId={null}
                attachment={item()}
                class="size-16 rounded-(--radius-box) border border-line-2"
                fit="cover"
                testID={`${props.testID}-${item().id}`}
              />
              <View class="absolute -right-1.5 -top-1.5 rounded-full bg-raised">
                <IconButton
                  icon="close"
                  size={20}
                  iconSize={14}
                  label={t("attachment.remove", { name: item().name })}
                  tip={false}
                  testID={`${props.testID}-${item().id}-remove`}
                  onPress={() => removeDraftAttachment(props.attachKey, item().id)}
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
