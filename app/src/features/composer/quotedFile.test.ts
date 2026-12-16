import { expect, test } from "nsh/test";
import { MAX_UPLOAD_BYTES, quotedFile } from "./quotedFile";

test("image quotes materialize local image bytes and preserve a matching file name", () => {
  const file = quotedFile("images/cover.JPG", "data:image/jpeg;base64,/9j/2Q==");
  if ("reason" in file) throw new Error(file.reason);
  expect(file.name).toBe("cover.JPG");
  expect(file.mime).toBe("image/jpeg");
  expect(Array.from(file.data)).toEqual([255, 216, 255, 217]);
  expect(quotedFile("Preview", "data:image/png;base64,iVBORw==").name).toBe("Preview.png");
  expect(quotedFile("File", "data:image/webp;base64,UklGRg==").name).toBe("File.webp");
  expect(quotedFile("clip", "data:image/gif;base64,R0lGOA==").name).toBe("clip.gif");
});

test("image quotes reject links, non-raster content and malformed or oversized data", () => {
  for (const src of ["https://example.org/img.png", "blob:local", "data:image/svg+xml;base64,PHN2Zy8+", "data:text/html;base64,PHAvPg=="]) {
    expect(quotedFile("image", src)).toEqual({ name: "image", reason: "unsupportedType" });
  }
  for (const value of ["", "$$#!", "AAA==", "A"]) {
    expect(quotedFile("image", `data:image/png;base64,${value}`)).toEqual({ name: "image.png", reason: "unreadable" });
  }
  const oversized = "A".repeat(Math.ceil(MAX_UPLOAD_BYTES / 3) * 4 + 4);
  expect(quotedFile("large", `data:image/png;base64,${oversized}`)).toEqual({ name: "large.png", reason: "tooLarge" });
});
