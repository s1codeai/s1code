import { computed, locale, signal, type Accessor } from "nsh";
import { Client } from "s1-native";
import { watch } from "../lib/reactive";
import { newThreadPermission } from "./selection";
import { isOnline, NO_WORKSPACE, threadKey } from "./session";
import { ensureScratchProject, type Chosen } from "./threads";
import type { ActionResult, AnswerView, Decision, ModelSelectionView, PostVote, RejectedAttachment, RoutineChange, SecretValueView, TaskStep, ThreadRef, WorkstreamBookView, WorkstreamPatch, WorkstreamStart } from "./types";

export type WorkstreamHome = { envId: string; projectId: string };

const unread: WorkstreamBookView = {
  contentsLoaded: false, feedLoaded: false, routinesLoaded: false, watchesLoaded: false, root: "", brief: "", memory: [], entries: [], notes: [], files: [], uploads: [],
  seenAt: 0, startedAt: 0, questions: [], stopped: [], asks: [], posts: [], more: false, routines: [], watches: [], subjects: [],
  tasksLoaded: false, tasks: [], tasksDone: 0,
};

export const supportsWorkModels = (envId: string) => Client.supportsWorkModels(envId);
export const supportsProjectTasks = (envId: string) => Client.supportsProjectTasks(envId);
export const supportsPostSources = (envId: string) => Client.supportsPostSources(envId);
export const supportsProjectOpening = (envId: string) => Client.supportsProjectOpening(envId);
export const supportsWorkstreams = (envId: string) => Client.supportsWorkstreams(envId);

export function workstreamBook(thread: () => ThreadRef | undefined): Accessor<WorkstreamBookView> {
  const book = signal(unread);
  const key = computed(() => {
    const open = thread();
    return open && threadKey(open);
  });
  watch(key, () => {
    const open = thread();
    if (!open) return book.set(unread);
    const { envId, threadId } = open;
    book.set(Client.workstreamBook(envId, threadId));
    return Client.onWorkstream(envId, threadId, (next) => book.set(next));
  });
  return () => book();
}

export const subjectsOf = ({ envId, threadId }: ThreadRef) => Client.workstreamBook(envId, threadId).subjects;

export async function createWorkstream(home: WorkstreamHome, commandId: string | undefined, title: string, model: ModelSelectionView, start: Omit<WorkstreamStart, "opening">): Promise<ActionResult> {
  const { envId } = home;
  const language = locale().startsWith("zh") ? "zh-CN" : "en";
  const opening = supportsProjectOpening(envId) ? language : undefined;
  const folder = home.projectId === NO_WORKSPACE ? await ensureScratchProject(envId) : { ok: true, id: home.projectId };
  if (!folder.ok || !folder.id) return folder;
  return Client.createWorkstream(envId, folder.id, model.agentId, { ...start, opening }, {
    commandId, title,
    permissionMode: newThreadPermission(envId, folder.id),
    interactionMode: "default",
    model: model.modelId,
    effort: model.effort,
    serviceTier: model.serviceTier,
  });
}

export const updateWorkstream = ({ envId, threadId }: ThreadRef, patch: Partial<WorkstreamPatch>) =>
  Client.updateWorkstream(envId, threadId, { inheritModel: false, noFallback: false, ...patch });

export const writeBrief = ({ envId, threadId }: ThreadRef, text: string) => Client.writeWorkstreamBrief(envId, threadId, text);
export const remember = ({ envId, threadId }: ThreadRef, text: string) => Client.rememberInWorkstream(envId, threadId, text);
export const forgetMemory = ({ envId, threadId }: ThreadRef, text: string) => Client.forgetInWorkstream(envId, threadId, text);
export const undoNote = ({ envId, threadId }: ThreadRef, id: number) => Client.undoWorkstreamNote(envId, threadId, id);
export const readMemory = ({ envId, threadId }: ThreadRef, name: string) => Client.readWorkstreamMemory(envId, threadId, name);
export const writeMemory = ({ envId, threadId }: ThreadRef, name: string, before: string, text: string) =>
  Client.writeWorkstreamMemory(envId, threadId, name, before, text);
export const removeMemory = ({ envId, threadId }: ThreadRef, name: string) => Client.removeWorkstreamMemory(envId, threadId, name);

export const makeFolder = ({ envId, threadId }: ThreadRef, path: string) => Client.makeWorkstreamFolder(envId, threadId, path);
export const moveFile = ({ envId, threadId }: ThreadRef, path: string, to: string) => Client.moveWorkstreamFile(envId, threadId, path, to);
export const pinFile = ({ envId, threadId }: ThreadRef, path: string, pinned: boolean) => Client.pinWorkstreamFile(envId, threadId, path, pinned);
export const removeFile = ({ envId, threadId }: ThreadRef, path: string) => Client.removeWorkstreamFile(envId, threadId, path);
export const dismissFileUpload = (id: string) => Client.dismissWorkstreamUpload(id);

export async function addFiles({ envId, threadId }: ThreadRef, folder: string | undefined, { uris, files }: Chosen): Promise<RejectedAttachment[]> {
  const read = await Promise.all(files.map(async ({ file, name, type, size }) => {
    const data = await file?.arrayBuffer().catch(() => undefined);
    return { name, mime: type, size, data: data && new Uint8Array(data) };
  }));
  return [
    ...(uris.length ? Client.addWorkstreamUris(envId, threadId, folder ?? null, uris) : []),
    ...(read.length ? Client.addWorkstreamFiles(envId, threadId, folder ?? null, read) : []),
  ];
}

export type AskRef = ThreadRef & { itemId: string };

const withoutCards = new Set<string>();

export function showsAsksInChat(envId: string): boolean {
  if (isOnline(envId)) {
    if (Client.supportsProjectAsks(envId)) withoutCards.delete(envId);
    else withoutCards.add(envId);
  }
  return !withoutCards.has(envId);
}

export const askCard = (source: string) => Client.askCard(source);
export const answerAsk = ({ envId, threadId, itemId }: AskRef, answers: AnswerView[]) => Client.answerAsk(envId, threadId, itemId, answers);
export const decideAsk = ({ envId, threadId, itemId }: AskRef, decision: Decision) => Client.decideAsk(envId, threadId, itemId, decision);
export const saveAskSecret = ({ envId, threadId, itemId }: AskRef, values: SecretValueView[]) => Client.saveAskSecret(envId, threadId, itemId, values);
export const skipAsk = ({ envId, threadId, itemId }: AskRef) => Client.skipAsk(envId, threadId, itemId);

export const replyToPost = ({ envId, threadId }: ThreadRef, postId: string, text: string) => Client.replyToPost(envId, threadId, postId, text);
export const pickPostOption = ({ envId, threadId }: ThreadRef, postId: string, option: number) => Client.pickPostOption(envId, threadId, postId, option);
export const votePost = ({ envId, threadId }: ThreadRef, postId: string, vote: PostVote | null) => Client.votePost(envId, threadId, postId, vote);
export const takePostStep = ({ envId, threadId }: ThreadRef, postId: string, text: string) => Client.takePostStep(envId, threadId, postId, text);
export const markPostOpened = ({ envId, threadId }: ThreadRef, postId: string) => Client.openPost(envId, threadId, postId);
export const removePost = ({ envId, threadId }: ThreadRef, postId: string) => Client.removePost(envId, threadId, postId);
export const showMorePosts = ({ envId, threadId }: ThreadRef) => Client.showMorePosts(envId, threadId);
export const seeFeed = ({ envId, threadId }: ThreadRef, at: number) => Client.seeWorkstreamFeed(envId, threadId, at);

export const taskPage = ({ envId, threadId }: ThreadRef, taskId: string) => Client.projectTaskPage(envId, threadId, taskId) ?? undefined;
export const newTaskId = () => Client.newProjectTaskId();
export const createTask = ({ envId, threadId }: ThreadRef, taskId: string, text: string, start: boolean) => Client.createProjectTask(envId, threadId, taskId, text, start);
export const renameTask = ({ envId, threadId }: ThreadRef, taskId: string, title: string) => Client.renameProjectTask(envId, threadId, taskId, title);
export const writeTask = ({ envId, threadId }: ThreadRef, taskId: string, before: string, text: string) => Client.writeProjectTask(envId, threadId, taskId, before, text);
export const startTasks = ({ envId, threadId }: ThreadRef, taskIds: string[]) => Client.startProjectTasks(envId, threadId, taskIds);
export const answerTask = ({ envId, threadId }: ThreadRef, taskId: string, text: string) => Client.answerProjectTask(envId, threadId, taskId, text);
export const moveTask = ({ envId, threadId }: ThreadRef, taskId: string, step: TaskStep) => Client.moveProjectTask(envId, threadId, taskId, step);

export const saveRoutine = ({ envId, threadId }: ThreadRef, routineId: string | undefined, change: RoutineChange) =>
  Client.saveRoutine(envId, threadId, routineId ?? null, change);
export const runRoutine = ({ envId, threadId }: ThreadRef, routineId: string) => Client.runRoutine(envId, threadId, routineId);
export const removeRoutine = ({ envId, threadId }: ThreadRef, routineId: string) => Client.removeRoutine(envId, threadId, routineId);

export const switchWatch = ({ envId, threadId }: ThreadRef, watchId: string, enabled: boolean) => Client.switchWatch(envId, threadId, watchId, enabled);
export const switchTopic = ({ envId, threadId }: ThreadRef, topic: string, enabled: boolean) => Client.switchTopic(envId, threadId, topic, enabled);
