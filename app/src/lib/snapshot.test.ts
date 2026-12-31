import { signal } from "nsh";
import { expect, test } from "nsh/test";
import { nothingSaved, progressiveResource, snapshotResource } from "./snapshot";

async function settled() {
  for (let turn = 0; turn < 8; turn += 1) await Promise.resolve();
}

function machine() {
  const online = signal(true);
  const asked: string[] = [];
  const answers: ((value: string) => void)[] = [];
  const load = (key: string) => {
    asked.push(key);
    return new Promise<string>((resolve) => answers.push(resolve));
  };
  const answer = async (value: string) => {
    answers.shift()?.(value);
    await settled();
  };
  return { online, asked, load, answer };
}

test("what was read stays while the machine is away and is read again when it returns", async () => {
  const { online, asked, load, answer } = machine();
  const saved = new Map<string, { value: string; fresh: boolean }>();
  const key = signal<string | null>("tree");
  const read = snapshotResource(key, (id) => saved.get(id), load, { online });
  expect(read()).toBeUndefined();
  expect(read.loading()).toBe(true);
  await answer("first");
  expect(read()).toBe("first");

  saved.set("tree", { value: "first", fresh: false });
  online.set(false);
  expect(read()).toBe("first");
  expect(read.loading()).toBe(false);
  expect(asked).toEqual(["tree"]);

  online.set(true);
  expect(read()).toBe("first");
  expect(asked).toEqual(["tree", "tree"]);
  await answer("second");
  expect(read()).toBe("second");
});

test("away, only what was saved is shown and nothing is asked", () => {
  const { online, asked, load } = machine();
  online.set(false);
  const key = signal<string | null>("saved");
  const read = snapshotResource(key, (id) => id === "saved" ? { value: "kept", fresh: true } : null, load, { online });
  expect(read()).toBe("kept");
  key.set("unknown");
  expect(read()).toBeUndefined();
  expect(read.error()).toBeUndefined();
  expect(asked).toEqual([]);
  online.set(true);
  expect(asked).toEqual(["unknown"]);
});

test("a failure belongs to what was asked and stays until the next answer", async () => {
  const key = signal<string | null>("first");
  const replies: Record<string, () => Promise<string>> = {
    first: () => Promise.reject(new Error("refused")),
    second: () => new Promise(() => {}),
  };
  const read = snapshotResource(key, nothingSaved, (id) => replies[id]?.() ?? Promise.resolve(""));
  await settled();
  expect(read.error() instanceof Error).toBe(true);
  replies.first = () => new Promise(() => {});
  read.refetch();
  expect(read.loading()).toBe(true);
  expect(read.error() instanceof Error).toBe(true);
  key.set("second");
  expect(read.error()).toBeUndefined();
});

test("a list read in steps keeps its last page while the machine is away", async () => {
  const { online, asked, load, answer } = machine();
  const read = progressiveResource(() => "list", load, online);
  await answer("page");
  expect(read()).toBe("page");
  online.set(false);
  expect(read()).toBe("page");
  online.set(true);
  expect(read()).toBe("page");
  expect(asked).toEqual(["list", "list"]);
});
