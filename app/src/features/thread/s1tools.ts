import { t } from "nsh/i18n";
import type { ItemLayout } from "../../store/types";

type Verb = { live: () => string; done: () => string };

const verbs = {
  open: { live: () => t("s1tool.open.live"), done: () => t("s1tool.open.done") },
  get: { live: () => t("s1tool.get.live"), done: () => t("s1tool.get.done") },
  delegate: { live: () => t("s1tool.delegate.live"), done: () => t("s1tool.delegate.done") },
  cancel: { live: () => t("s1tool.cancel.live"), done: () => t("s1tool.cancel.done") },
  list: { live: () => t("s1tool.list.live"), done: () => t("s1tool.list.done") },
  read: { live: () => t("s1tool.read.live"), done: () => t("s1tool.read.done") },
  send: { live: () => t("s1tool.send.live"), done: () => t("s1tool.send.done") },
  wait: { live: () => t("s1tool.wait.live"), done: () => t("s1tool.wait.done") },
  interrupt: { live: () => t("s1tool.interrupt.live"), done: () => t("s1tool.interrupt.done") },
  start: { live: () => t("s1tool.start.live"), done: () => t("s1tool.start.done") },
  create: { live: () => t("s1tool.create.live"), done: () => t("s1tool.create.done") },
  check: { live: () => t("s1tool.check.live"), done: () => t("s1tool.check.done") },
  update: { live: () => t("s1tool.update.live"), done: () => t("s1tool.update.done") },
  organize: { live: () => t("s1tool.organize.live"), done: () => t("s1tool.organize.done") },
  search: { live: () => t("s1tool.search.live"), done: () => t("s1tool.search.done") },
  configure: { live: () => t("s1tool.configure.live"), done: () => t("s1tool.configure.done") },
  transfer: { live: () => t("s1tool.transfer.live"), done: () => t("s1tool.transfer.done") },
  submit: { live: () => t("s1tool.submit.live"), done: () => t("s1tool.submit.done") },
  handoff: { live: () => t("s1tool.handoff.live"), done: () => t("s1tool.handoff.done") },
  prepare: { live: () => t("s1tool.prepare.live"), done: () => t("s1tool.prepare.done") },
  discard: { live: () => t("s1tool.discard.live"), done: () => t("s1tool.discard.done") },
  stop: { live: () => t("s1tool.stop.live"), done: () => t("s1tool.stop.done") },
  link: { live: () => t("s1tool.link.live"), done: () => t("s1tool.link.done") },
  unlink: { live: () => t("s1tool.unlink.live"), done: () => t("s1tool.unlink.done") },
  use: { live: () => t("s1tool.use.live"), done: () => t("s1tool.use.done") },
  ask: { live: () => t("s1tool.ask.live"), done: () => t("s1tool.ask.done") },
  show: { live: () => t("s1tool.show.live"), done: () => t("s1tool.show.done") },
} satisfies Record<string, Verb>;

const objects = {
  capabilities: () => t("s1tool.object.capabilities"),
  childTask: () => t("s1tool.object.childTask"),
  taskStatus: () => t("s1tool.object.taskStatus"),
  task: () => t("s1tool.object.task"),
  chats: () => t("s1tool.object.chats"),
  chat: () => t("s1tool.object.chat"),
  pending: () => t("s1tool.object.pending"),
  backgroundWaits: () => t("s1tool.object.backgroundWaits"),
  queue: () => t("s1tool.object.queue"),
  output: () => t("s1tool.object.output"),
  worktreeStatus: () => t("s1tool.object.worktreeStatus"),
  worktrees: () => t("s1tool.object.worktrees"),
  worktreeHandoff: () => t("s1tool.object.worktreeHandoff"),
  workspaces: () => t("s1tool.object.workspaces"),
  workspace: () => t("s1tool.object.workspace"),
  upload: () => t("s1tool.object.upload"),
  attachment: () => t("s1tool.object.attachment"),
  chatAttachments: () => t("s1tool.object.chatAttachments"),
  workflow: () => t("s1tool.object.workflow"),
  environments: () => t("s1tool.object.environments"),
  environment: () => t("s1tool.object.environment"),
  tool: () => t("s1tool.object.tool"),
  userMessage: () => t("s1tool.object.userMessage"),
  secret: () => t("s1tool.object.secret"),
  page: () => t("s1tool.object.page"),
  browser: () => t("s1tool.object.browser"),
  tab: () => t("s1tool.object.tab"),
} satisfies Record<string, () => string>;

type Presentation = { verb: keyof typeof verbs; object: keyof typeof objects };

const tools: Record<string, Presentation> = {
  orchestrator_capabilities: { verb: "get", object: "capabilities" },
  delegate_task: { verb: "delegate", object: "childTask" },
  task_status: { verb: "get", object: "taskStatus" },
  task_cancel: { verb: "cancel", object: "task" },
  s1_thread_list: { verb: "list", object: "chats" },
  s1_thread_read: { verb: "read", object: "chat" },
  s1_thread_send: { verb: "send", object: "chat" },
  s1_thread_wait: { verb: "wait", object: "chat" },
  s1_thread_interrupt: { verb: "interrupt", object: "chat" },
  s1_thread_launch: { verb: "start", object: "chat" },
  create_threads: { verb: "create", object: "chats" },
  s1_pending_request: { verb: "check", object: "pending" },
  s1_background_wait: { verb: "update", object: "backgroundWaits" },
  s1_thread_update: { verb: "update", object: "chat" },
  s1_thread_organize: { verb: "organize", object: "chats" },
  s1_thread_search: { verb: "search", object: "chats" },
  s1_thread_configure: { verb: "configure", object: "chat" },
  s1_thread_transfer: { verb: "transfer", object: "chat" },
  s1_queue: { verb: "update", object: "queue" },
  s1_submit_output: { verb: "submit", object: "output" },
  s1_worktree_status: { verb: "get", object: "worktreeStatus" },
  s1_worktree_list: { verb: "list", object: "worktrees" },
  s1_worktree_handoff: { verb: "handoff", object: "worktreeHandoff" },
  s1_project_list: { verb: "list", object: "workspaces" },
  s1_project_read: { verb: "read", object: "workspace" },
  s1_attachment_prepare_upload: { verb: "prepare", object: "upload" },
  s1_attachment_discard: { verb: "discard", object: "attachment" },
  s1_thread_send_attachments: { verb: "send", object: "chatAttachments" },
  s1_workflow_stop: { verb: "stop", object: "workflow" },
  s1_environment_links: { verb: "list", object: "environments" },
  s1_environment_link: { verb: "link", object: "environment" },
  s1_environment_unlink: { verb: "unlink", object: "environment" },
  s1_thread_handoff: { verb: "handoff", object: "chat" },
  send_to_user: { verb: "send", object: "userMessage" },
  request_secret: { verb: "ask", object: "secret" },
  html_render: { verb: "show", object: "page" },
  preview_open: { verb: "open", object: "tab" },
  preview_status: { verb: "check", object: "browser" },
  preview_navigate: { verb: "open", object: "page" },
  preview_act: { verb: "use", object: "browser" },
  preview_snapshot: { verb: "read", object: "page" },
  preview_wait_for: { verb: "wait", object: "page" },
};

const standalone = new Set(["send_to_user", "request_secret", "s1_environment_link", "s1_thread_handoff", "html_render"]);

const SERVERS = new Set(["s1code", "s1code-direct", "s1code_direct", "s1"]);
const PREFIXED = /^mcp_{1,2}(?:s1code(?:[-_]direct)?|s1)_{1,2}([a-z0-9_]+)$/;

export function s1ToolName(tool: string, server: string | undefined): string | undefined {
  const prefixed = PREFIXED.exec(tool)?.[1];
  if (prefixed) return prefixed;
  if (server && SERVERS.has(server)) return tool;
  if (/^s1_[a-z0-9_]+$/.test(tool)) return tool;
  return undefined;
}

export function s1ToolText(name: string, live: boolean, shown = false): string {
  const presentation = name === "preview_open" && shown ? { verb: "show" as const, object: "page" as const } : tools[name] ?? { verb: "use", object: "tool" };
  const verb = verbs[presentation.verb];
  return t("s1tool.sentence", { verb: live ? verb.live() : verb.done(), object: objects[presentation.object]() });
}

export function shownElsewhere(item: ItemLayout): boolean {
  if (item.kind !== "generic" || item.status === "failed") return false;
  const name = s1ToolName(item.tool, item.target || undefined);
  return name !== undefined && standalone.has(name);
}
