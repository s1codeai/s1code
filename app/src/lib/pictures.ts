import { platform } from "nsh";

declare const isSecureContext: boolean | undefined;

export const copiesPictures = platform.os !== "web" || (typeof isSecureContext === "boolean" && isSecureContext);

const taken = /^image\/(?:png|jpeg|gif|webp)$/i;

export const isPicture = (type: string | null | undefined) => !!type && taken.test(type);

export const isPictureData = (src: string | null | undefined) => isPicture(/^data:([^;,]+);base64,/i.exec(src ?? "")?.[1]);

export const isPictureFile = (path: string) => /\.(?:png|jpe?g|gif|webp)$/i.test(path);
