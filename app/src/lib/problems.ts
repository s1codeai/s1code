export type Problem = { at: number; what: string; detail: string };

const KEPT = 50;
const kept: Problem[] = [];
const told = new Set<string>();
let tell: (problem: Problem) => void = () => {};

function describe(value: unknown): string {
  if (value instanceof Error) return value.stack ?? value.message;
  return typeof value === "string" ? value : JSON.stringify(value) ?? String(value);
}

function record(what: string, details: unknown[]): Problem {
  console.error(what, ...details);
  const problem = { at: Date.now(), what, detail: details.map(describe).filter(Boolean).join(" ") };
  kept.push(problem);
  if (kept.length > KEPT) kept.shift();
  return problem;
}

export function logShownFailure(what: string, ...details: unknown[]) {
  record(what, details);
}

export function logProblem(what: string, ...details: unknown[]) {
  const problem = record(what, details);
  if (told.has(what)) return;
  told.add(what);
  tell(problem);
}

export function onProblem(listener: (problem: Problem) => void) {
  tell = listener;
}

export const recentProblems = (): readonly Problem[] => kept;

export function problemText(problems: readonly Problem[]): string {
  return problems.map(({ at, what, detail }) => `${new Date(at).toISOString()} ${what}${detail ? `: ${detail}` : ""}`).join("\n");
}
