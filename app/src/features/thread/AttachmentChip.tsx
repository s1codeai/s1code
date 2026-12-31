import { Image, signal, View, type ViewRef } from "nsh";
import { t } from "nsh/i18n";
import { chatImage } from "../../store/images";
import { corner } from "../../ui/control";
import { FileIcon } from "../../ui/FileIcon";
import { Mention } from "../../ui/Mention";
import { Pressable } from "../../ui/Pressable";
import { ResultContext } from "../../ui/Result";
import { HoverCardTip } from "../../ui/Tip";
import { Txt } from "../../ui/Txt";
import { FailureMark, failureSlot } from "../../ui/failure";
import { FileMenu } from "../workbench/FileItems";
import { openFile, typeSize, type AttachmentSubject } from "./openFile";

export function AttachmentChip(props: { subject: AttachmentSubject; gallery: AttachmentSubject[] }) {
  const host = ResultContext();
  const file = () => props.subject.attachment;
  const { src } = chatImage(() => file().kind === "image" ? {
    kind: "attachment", envId: props.subject.envId, threadId: props.subject.threadId, id: file().id,
  } : null);
  const detail = () => typeSize(file().name, file().sizeBytes, file().mimeType);
  const failure = failureSlot();
  const hovering = signal(false);
  let trigger: ViewRef | undefined;
  const open = () => openFile({ host, subject: props.subject, gallery: props.gallery, trigger, testID: "sent-attachment" });
  const card = () => (
    <View class="gap-1.5 py-1">
      <View class={`items-center justify-center overflow-hidden bg-surface-1 ${corner.row}`}>
        <If when={src()} else={
          <View class="items-center justify-center" classList={{ "h-33": file().kind === "image", "p-3": file().kind !== "image" }}><FileIcon path={file().name} size={32} /></View>
        }>
          {(url) => <Image src={url()} accessibilityElementsHidden class="h-33 w-full object-contain" />}
        </If>
      </View>
      <Txt weight="semibold" lines={1} middle>{file().name}</Txt>
      <Txt size="small" tone="3" lines={1}>{detail()}</Txt>
    </View>
  );
  return (
    <FileMenu subject={props.subject} failure={failure} open={open} trigger={
      <Pressable shape="reference" label={t("attachment.open", { name: file().name })} description={detail()}
        testID="sent-attachment" buttonRef={button => { trigger = button; }} onPress={open}
        tooltip={<HoverCardTip size="small" placement="top" testID="sent-attachment-card"
          open={hovering()} onOpenChange={hovering.set} content={card} />}>
        <Mention kind="file" place="message" label={file().name} copyText={file().name}
          leading={<If when={src()} else={<FileIcon path={file().name} />}>
            {(url) => <Image src={url()} testID="sent-attachment-thumbnail" accessibilityElementsHidden class={`size-4 object-cover ${corner.glyph}`} />}
          </If>}
        ><FailureMark slot={failure} /></Mention>
      </Pressable>
    } />
  );
}
