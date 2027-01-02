import { t } from "nsh/i18n";
import type { SubjectView } from "../../store/types";

const names: Record<string, () => string> = {
  agents: () => t("topic.agents"),
  peers: () => t("topic.peers"),
  tools: () => t("topic.tools"),
  interface: () => t("topic.interface"),
  community: () => t("topic.community"),
};

export const subjectName = ({ topic, name }: Pick<SubjectView, "topic" | "name">) => names[topic]?.() ?? name ?? topic;
