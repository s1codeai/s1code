import { t } from "nsh/i18n";
import { joinParts } from "../../i18n/format";
import { projectOf, agentOf, threadOf } from "../../store/session";
import { modelOf } from "../../store/models";
import type { ThreadRef } from "../../store/types";
import type { MentionHint } from "../../ui/Mention";
import { familyName } from "../composer/modelChoices";
import { agentName, workspaceName } from "../../shared/names";

export function modelReference(agentId: string, modelId: string, envId: string): { label: string; agentKind: string; hint: MentionHint } | undefined {
  const agent = agentOf(agentId, envId);
  const model = modelOf(agent, modelId);
  if (!agent || !model) return undefined;
  const label = familyName(agent.models, model.modelId) ?? model.name;
  return { label, agentKind: agent.kind, hint: { label, detail: agent.name } };
}

export function threadHint(target: ThreadRef, fallback: string): MentionHint {
  const thread = threadOf(target.threadId, target.envId);
  if (!thread) return { label: fallback || t("link.chat"), detail: t("link.openChat") };
  const project = projectOf(thread);
  return {
    label: thread.title || fallback || t("link.chat"),
    detail: joinParts([workspaceName(project), agentName(thread.agentId, thread.envId)].filter(Boolean)),
  };
}

export function fileHint(path: string, line?: number): MentionHint {
  return {
    label: line ? t("detail.location", { path, line }) : path,
    detail: t("link.openFile"),
  };
}
