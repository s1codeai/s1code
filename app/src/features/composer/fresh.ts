import { signal } from "nsh";

const arms = signal<ReadonlyMap<string, number>>(new Map());
let nextArm = 0;

export function isClearCommand(text: string): boolean {
  return /^\/clear\s*$/i.test(text.trim());
}

export function freshArm(threadId: string | null): number | undefined {
  return threadId ? arms().get(threadId) : undefined;
}

export function armFresh(threadId: string) {
  nextArm += 1;
  const next = new Map(arms());
  next.set(threadId, nextArm);
  arms.set(next);
}

export function disarmFresh(threadId: string, arm?: number) {
  const current = arms().get(threadId);
  if (current === undefined || (arm !== undefined && current !== arm)) return;
  const next = new Map(arms());
  next.delete(threadId);
  arms.set(next);
}
