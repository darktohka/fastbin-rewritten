import type { DocumentCrypto } from "@/lib/api";

export const CRYPTO_ITERATIONS = 210_000;

export interface EncryptedPayload {
  contents: string;
  crypto: DocumentCrypto;
}

// 64 characters: 256 is evenly divisible by 64, so `byte & 63` is unbiased.
const PASSWORD_ALPHABET =
  "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

const SALT_LENGTH = 16;
const IV_LENGTH = 12;

function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  const chunkSize = 0x8000;

  for (let offset = 0; offset < bytes.length; offset += chunkSize) {
    const chunk = bytes.subarray(offset, offset + chunkSize);
    binary += String.fromCharCode(...chunk);
  }

  return btoa(binary);
}

function base64ToBytes(value: string): Uint8Array<ArrayBuffer> {
  const binary = atob(value);
  const bytes = new Uint8Array(binary.length);

  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }

  return bytes;
}

async function deriveKey(
  password: string,
  salt: Uint8Array<ArrayBuffer>,
  iterations: number,
): Promise<CryptoKey> {
  const material = await crypto.subtle.importKey(
    "raw",
    new TextEncoder().encode(password),
    "PBKDF2",
    false,
    ["deriveKey"],
  );

  return crypto.subtle.deriveKey(
    {
      name: "PBKDF2",
      salt,
      iterations,
      hash: "SHA-256",
    },
    material,
    { name: "AES-GCM", length: 256 },
    false,
    ["encrypt", "decrypt"],
  );
}

export async function encryptText(
  password: string,
  plaintext: string,
): Promise<EncryptedPayload> {
  const salt = crypto.getRandomValues(new Uint8Array(SALT_LENGTH));
  const iv = crypto.getRandomValues(new Uint8Array(IV_LENGTH));
  const key = await deriveKey(password, salt, CRYPTO_ITERATIONS);
  const ciphertext = await crypto.subtle.encrypt(
    { name: "AES-GCM", iv },
    key,
    new TextEncoder().encode(plaintext),
  );

  return {
    contents: bytesToBase64(new Uint8Array(ciphertext)),
    crypto: {
      alg: "AES-256-GCM",
      kdf: "PBKDF2-SHA256",
      salt: bytesToBase64(salt),
      iv: bytesToBase64(iv),
      iterations: CRYPTO_ITERATIONS,
    },
  };
}

export async function decryptText(
  password: string,
  contentsBase64: string,
  params: DocumentCrypto | undefined,
): Promise<string> {
  if (!params) {
    throw new Error("This snippet is missing its encryption parameters.");
  }

  if (params.alg !== "AES-256-GCM" || params.kdf !== "PBKDF2-SHA256") {
    throw new Error("Unsupported encryption parameters.");
  }

  const iterations =
    Number.isFinite(params.iterations) && params.iterations > 0
      ? Math.floor(params.iterations)
      : CRYPTO_ITERATIONS;

  const salt = base64ToBytes(params.salt);
  const iv = base64ToBytes(params.iv);
  const key = await deriveKey(password, salt, iterations);

  try {
    const plaintext = await crypto.subtle.decrypt(
      { name: "AES-GCM", iv },
      key,
      base64ToBytes(contentsBase64),
    );

    return new TextDecoder().decode(plaintext);
  } catch {
    throw new Error("Incorrect password. Please try again.");
  }
}

export function generatePassword(): string {
  const bytes = crypto.getRandomValues(new Uint8Array(20));
  let password = "";

  for (const byte of bytes) {
    password += PASSWORD_ALPHABET[byte & 63];
  }

  return password;
}
