import type { ViewRef } from "nsh";
import { chatImage } from "../../store/images";
import type { AttachmentView } from "../../store/types";
import { openFileInWorkbench } from "../../shared/panes";
import { LargeImage } from "../../ui/ImagePreview";
import type { ResultHost } from "../../ui/Result";

type Area = { width: number; height: number };

export type AttachmentSubject = { kind: "attachment"; envId: string; threadId: string | null; attachment: AttachmentView };
export type WorkspaceSubject = { kind: "workspace"; envId: string; threadId: string | null; path: string; line?: number };
export type FileSubject = AttachmentSubject | WorkspaceSubject;

export type OpenFileRequest = {
  host: ResultHost | null;
  subject: FileSubject;
  testID: string;
  trigger?: ViewRef;
  gallery?: FileSubject[];
};

function AttachmentImage(props: { subject: AttachmentSubject; area: Area }) {
  const { src } = chatImage(() => ({
    kind: "attachment", envId: props.subject.envId, threadId: props.subject.threadId, id: props.subject.attachment.id,
  }));
  return <If when={src()}>{(url) => <LargeImage src={url()} name={props.subject.attachment.name} area={props.area} />}</If>;
}

export function openFile(request: OpenFileRequest) {
  const { subject } = request;
  switch (subject.kind) {
    case "workspace":
      openFileInWorkbench(subject.path, subject.line);
      return;
    case "attachment":
      if (subject.attachment.kind !== "image") return;
      request.host?.open({
        title: subject.attachment.name,
        testID: `${request.testID}-preview`,
        trigger: request.trigger,
        image: true,
        render: (area) => <AttachmentImage subject={subject} area={area()} />,
      });
  }
}
