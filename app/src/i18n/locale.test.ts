import { expect, test } from "nsh/test";
import { languageFor } from "./locale";

test("the app speaks the first language of the computer it knows, and English when it knows none", () => {
  expect(languageFor(["zh-Hans-CN", "en-US"])).toBe("zh-CN");
  expect(languageFor(["zh-CN"])).toBe("zh-CN");
  expect(languageFor(["zh-Hant-TW"])).toBe("zh-CN");
  expect(languageFor(["fr-FR", "zh-Hans-FR"])).toBe("zh-CN");
  expect(languageFor(["en-GB", "zh-Hans-CN"])).toBe("en-GB");
  expect(languageFor(["fr-FR"])).toBe("en");
  expect(languageFor([])).toBe("en");
});
