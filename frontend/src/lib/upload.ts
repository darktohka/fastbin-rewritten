import { createDocument } from "@/lib/api";
import { encryptText } from "@/lib/crypto";
import { languageForId } from "@/lib/languages";

export interface UploadOptions {
  contents: string;
  languageId: string;
  author?: string;
  expiresIn?: number;
  password?: string;
  captchaToken?: string | null;
}

export interface UploadResult {
  /** URL path segment (may include a file extension for highlighting). */
  key: string;
  /** Storage id without extension (same as the API `key`). */
  storageKey: string;
  secret: string;
  expiresAt: number | null;
}

export function keyWithExtension(storageKey: string, languageId: string) {
  const language = languageForId(languageId);

  if (!language?.extension) {
    return storageKey;
  }

  return `${storageKey}.${language.extension}`;
}

export async function upload({
  contents,
  languageId,
  author,
  expiresIn,
  password,
  captchaToken,
}: UploadOptions): Promise<UploadResult> {
  if (!contents.length) {
    throw new Error("Contents is too short.");
  }

  let body = contents;
  let encrypted = false;
  let crypto: Awaited<ReturnType<typeof encryptText>>["crypto"] | undefined;

  if (password) {
    const payload = await encryptText(password, contents);
    body = payload.contents;
    encrypted = true;
    crypto = payload.crypto;
  }

  const result = await createDocument(
    {
      contents: body,
      ...(author ? { author } : {}),
      ...(typeof expiresIn === "number" ? { expiresIn } : {}),
      ...(encrypted ? { encrypted: true, crypto } : {}),
    },
    captchaToken,
  );

  return {
    key: keyWithExtension(result.key, languageId),
    storageKey: result.key,
    secret: result.secret,
    expiresAt: result.expiresAt,
  };
}
