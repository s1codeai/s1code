import type { JSX } from "nsh";
import { draftAttachments, draftOf, setDraft } from "../../shared/drafts";
import { agentOf, agentsIn, canSend } from "../../store/session";
import type { ModelSelectionView, PermissionMode, ProjectView } from "../../store/types";
import { ComposerBar } from "../composer/ComposerBar";
import { ModelPicker } from "../composer/ModelPicker";

export type StartIds = Record<"input" | "bar" | "plus" | "send" | "controls" | "menu" | "agent", string>;

export function StartComposer(props: {
  envId: string;
  draftKey: string;
  project?: ProjectView;
  filesFrom?: string;
  model?: ModelSelectionView;
  permission: PermissionMode;
  permissionCeiling?: PermissionMode;
  agentLockReason?: string;
  placeholder: string;
  ids: StartIds;
  autoFocus?: boolean;
  statusLeading?: JSX.Element;
  onChoose: (choice: ModelSelectionView) => void;
  onPermission: (mode: PermissionMode) => void;
  onSend: (text: string) => void;
}) {
  const agent = () => agentOf(props.model?.agentId, props.envId);
  const draft = () => draftOf(props.draftKey);
  const ready = () => canSend(props.envId) && agent() !== undefined && (draft().trim().length > 0 || draftAttachments(props.draftKey).length > 0);
  return (
    <ComposerBar envId={props.envId} project={props.project} filesFrom={props.filesFrom} agentId={agent()?.agentId} inputID={props.ids.input} barID={props.ids.bar}
      plusID={props.ids.plus} sendID={props.ids.send} attachments={agent()?.capabilities.attachments === true} attachKey={props.draftKey} draftKey={props.draftKey}
      draft={draft()} placeholder={props.placeholder} autoFocus={props.autoFocus} controlsBelow controlsTestID={props.ids.controls} disabled={!ready()}
      statusLeading={props.statusLeading}
      onChange={(text, edit) => setDraft(props.draftKey, text, edit)} onSend={(text) => { if (ready()) props.onSend(text); }}
      picker={(panel) => <ModelPicker panel={panel} envId={props.envId} catalog={agentsIn(props.envId)} testID={props.ids.menu} agentTestID={props.ids.agent}
        selection={props.model} permission={props.permission} permissionCeiling={props.permissionCeiling} agentLockReason={props.agentLockReason}
        onChoose={(choice) => { props.onChoose(choice); }} onPermission={props.onPermission} />} />
  );
}
