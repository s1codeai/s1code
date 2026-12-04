import { t } from "nsh/i18n";
import { joinParts } from "../../i18n/format";
import { agents, allThreads, projectOf } from "../../store/client";
import type { MentionHint } from "../../ui/Mention";
import { familyName } from "../composer/modelChoices";
import { agentName, workspaceName } from "../shell/names";

export function modelReference(agentId: string, modelId: string): { label: string; agentKind: string; hint: MentionHint } | undefined {
  const agent = agents().find((candidate) => candidate.agentId === agentId);
  const model = agent?.models.find((candidate) => candidate.modelId === modelId);
  if (!agent || !model) return undefined;
  const label = familyName(agent.models, model.modelId) ?? model.name;
  return { label, agentKind: agent.kind, hint: { label, detail: agent.name } };
}

export function threadHint(threadId: string, fallback: string): MentionHint {
  const thread = allThreads().find((candidate) => candidate.threadId === threadId);
  if (!thread) return { label: fallback || t("link.chat"), detail: t("link.openChat") };
  const project = projectOf(thread);
  return {
    label: thread.title || fallback || t("link.chat"),
    detail: joinParts([workspaceName(project), agentName(thread.agentId)].filter(Boolean)),
  };
}

export function fileHint(path: string, line?: number): MentionHint {
  return {
    label: line ? t("detail.location", { path, line }) : path,
    detail: t("link.openFile"),
  };
}
