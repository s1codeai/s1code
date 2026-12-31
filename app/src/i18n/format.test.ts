import { expect, test } from "nsh/test";
import { joinSentences, memoryUse, storageSize } from "./format";

test("sentences are joined the way their language writes them", () => {
  expect(joinSentences(["Chats stay there.", "", "s1code stops."])).toBe("Chats stay there. s1code stops.");
  expect(joinSentences(["对话留在那里。", "", "服务会停止。"])).toBe("对话留在那里。服务会停止。");
  expect(joinSentences(["", ""])).toBe("");
});

test("sizes from a hundred up drop their decimals", () => {
  const gib = 1024 ** 3;
  expect(storageSize(88_400_000_000)).toBe("88.4 GB");
  expect(storageSize(182_000_000_000)).toBe("182 GB");
  expect(memoryUse(19.8 * gib, 32 * gib)).toBe("19.8 / 32 GB");
  expect(memoryUse(108.4 * gib, 128 * gib)).toBe("108 / 128 GB");
});
