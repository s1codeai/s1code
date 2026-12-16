import { baseName } from "../thread/paths";

export const MAX_UPLOAD_BYTES = 10 * 1024 * 1024;

type ImageFile = { name: string; mime: string; data: Uint8Array };
type Invalid = { name: string; reason: "unreadable" | "unsupportedType" | "tooLarge" };

export function quotedFile(label: string, src: string): ImageFile | Invalid {
  const prefix = /^data:image\/(png|jpeg|gif|webp);base64,/i.exec(src);
  const type = prefix?.[1]?.toLowerCase();
  const stem = baseName(label).replace(/[`\r\n]/g, " ").trim() || "image";
  if (!prefix || !type) return { name: stem, reason: "unsupportedType" };
  const extension = type === "jpeg" ? "jpg" : type;
  const suffix = /\.(png|jpe?g|gif|webp)$/i.exec(stem)?.[1]?.toLowerCase();
  const name = suffix === type || suffix === extension ? stem : `${stem}.${extension}`;
  const value = src.slice(prefix[0].length);
  if (value.length > 4 * Math.ceil(MAX_UPLOAD_BYTES / 3)) return { name, reason: "tooLarge" };
  const badLength = value.endsWith("=") ? value.length % 4 !== 0 : value.length % 4 === 1;
  if (!value || badLength || !/^[A-Za-z0-9+/]+={0,2}$/.test(value)) return { name, reason: "unreadable" };
  try {
    const data = Buffer.from(value, "base64");
    if (data.length > MAX_UPLOAD_BYTES) return { name, reason: "tooLarge" };
    if (!data.length) return { name, reason: "unreadable" };
    return { name, mime: `image/${type}`, data };
  } catch {
    return { name, reason: "unreadable" };
  }
}
