import { expect, test } from "nsh/test";
import { isPicture, isPictureData, isPictureFile } from "./pictures";

test("only pictures that a clipboard and an agent take count as pictures", () => {
  expect(["image/png", "image/JPEG", "image/gif", "image/webp"].every(isPicture)).toBe(true);
  expect(["image/svg+xml", "text/plain", "", null, undefined].some(isPicture)).toBe(false);
  expect(isPictureData("data:image/png;base64,AAAA")).toBe(true);
  expect(["data:image/svg+xml;base64,AAAA", "https://example.com/a.png", null].some(isPictureData)).toBe(false);
  expect(["shot.PNG", "docs/photo.jpeg", "a.webp"].every(isPictureFile)).toBe(true);
  expect(["flow.svg", "png", "a.png.txt"].some(isPictureFile)).toBe(false);
});
