export interface ExpiryOption {
  label: string;
  seconds: number | null;
}

export interface AppConfig {
  ok: true;
  version: string;
  captcha: {
    enabled: boolean;
    endpoint: string;
  };
  limits: {
    maxBodyLength: number;
  };
  expiryOptions: ExpiryOption[];
}

export interface DocumentCrypto {
  alg: string;
  kdf: string;
  salt: string;
  iv: string;
  iterations: number;
}

export interface StoredDocument {
  ok: true;
  contents: string;
  encrypted: boolean;
  crypto?: DocumentCrypto;
  author: string | null;
  createdAt: number;
  expiresAt: number | null;
}

export interface CreatedDocument {
  ok: true;
  key: string;
  secret: string;
  expiresAt: number | null;
}

export interface DeleteInfo {
  ok: true;
  key: string;
}

export interface CreateDocumentPayload {
  contents: string;
  author?: string;
  expiresIn?: number;
  encrypted?: boolean;
  crypto?: DocumentCrypto;
}

/** Mirrors the backend's built-in list; used when /api/config is unreachable. */
export const DEFAULT_EXPIRY_OPTIONS: ExpiryOption[] = [
  { label: "no expiry", seconds: null },
  { label: "1 hour", seconds: 3600 },
  { label: "6 hours", seconds: 21600 },
  { label: "12 hours", seconds: 43200 },
  { label: "1 day", seconds: 86400 },
  { label: "3 days", seconds: 259200 },
  { label: "1 week", seconds: 604800 },
  { label: "1 month", seconds: 2592000 },
];

export class ApiError extends Error {
  readonly status: number;

  constructor(message: string, status: number) {
    super(message);
    this.name = "ApiError";
    this.status = status;
  }
}

async function readJson(response: Response): Promise<unknown> {
  const contentType = response.headers.get("content-type") ?? "";

  if (!contentType.includes("application/json")) {
    const text = await response.text().catch(() => "");
    const detail = text.trim().slice(0, 300);
    throw new ApiError(
      detail || `Request failed with status ${response.status}.`,
      response.status,
    );
  }

  try {
    return await response.json();
  } catch {
    throw new ApiError(
      `Request failed with status ${response.status}.`,
      response.status,
    );
  }
}

function errorMessage(body: unknown, fallback: string): string {
  if (
    body &&
    typeof body === "object" &&
    "error" in body &&
    typeof (body as { error?: unknown }).error === "string"
  ) {
    return (body as { error: string }).error;
  }

  return fallback;
}

export async function fetchAppConfig(): Promise<AppConfig> {
  const response = await fetch("/api/config", {
    headers: { Accept: "application/json" },
    credentials: "same-origin",
  });

  const body = await readJson(response);

  if (!response.ok || !body || (body as { ok?: unknown }).ok !== true) {
    throw new ApiError(
      errorMessage(body, `Failed to load configuration (${response.status}).`),
      response.status,
    );
  }

  return body as AppConfig;
}

export async function fetchDocument(
  storageKey: string,
): Promise<StoredDocument | null> {
  const response = await fetch(
    `/api/documents/${encodeURIComponent(storageKey)}`,
    {
      headers: { Accept: "application/json" },
      credentials: "same-origin",
    },
  );

  if (response.status === 404) {
    return null;
  }

  const body = await readJson(response);

  if (!response.ok || !body || (body as { ok?: unknown }).ok !== true) {
    throw new ApiError(
      errorMessage(body, `Failed to load snippet (${response.status}).`),
      response.status,
    );
  }

  return body as StoredDocument;
}

export async function createDocument(
  payload: CreateDocumentPayload,
  captchaToken?: string | null,
): Promise<CreatedDocument> {
  const response = await fetch("/api/documents", {
    method: "POST",
    headers: {
      Accept: "application/json",
      "Content-Type": "application/json",
      ...(captchaToken ? { "X-Captcha-Token": captchaToken } : {}),
    },
    credentials: "same-origin",
    body: JSON.stringify(payload),
  });

  const body = await readJson(response);

  if (!response.ok || !body || (body as { ok?: unknown }).ok !== true) {
    throw new ApiError(
      errorMessage(body, `Failed to create snippet (${response.status}).`),
      response.status,
    );
  }

  return body as CreatedDocument;
}

export async function fetchDeleteInfo(secret: string): Promise<DeleteInfo> {
  const response = await fetch(`/api/delete/${encodeURIComponent(secret)}`, {
    headers: { Accept: "application/json" },
    credentials: "same-origin",
  });

  const body = await readJson(response);

  if (!response.ok || !body || (body as { ok?: unknown }).ok !== true) {
    throw new ApiError(
      errorMessage(
        body,
        `Failed to validate delete token (${response.status}).`,
      ),
      response.status,
    );
  }

  return body as DeleteInfo;
}

export async function deleteDocument(secret: string): Promise<DeleteInfo> {
  const response = await fetch(`/api/delete/${encodeURIComponent(secret)}`, {
    method: "DELETE",
    headers: { Accept: "application/json" },
    credentials: "same-origin",
  });

  const body = await readJson(response);

  if (!response.ok || !body || (body as { ok?: unknown }).ok !== true) {
    throw new ApiError(
      errorMessage(body, `Failed to delete snippet (${response.status}).`),
      response.status,
    );
  }

  return body as DeleteInfo;
}

export async function fetchReadme(): Promise<string> {
  const response = await fetch("/api/about", {
    headers: { Accept: "application/json" },
    credentials: "same-origin",
  });

  const body = await readJson(response);

  if (
    !response.ok ||
    !body ||
    (body as { ok?: unknown }).ok !== true ||
    typeof (body as { readme?: unknown }).readme !== "string"
  ) {
    throw new ApiError(
      errorMessage(body, `Failed to load the README (${response.status}).`),
      response.status,
    );
  }

  return (body as { readme: string }).readme;
}
