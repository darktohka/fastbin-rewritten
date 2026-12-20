/**
 * In-memory cache of decrypted snippet contents, keyed by storage key.
 *
 * Lives for the lifetime of the tab only: cloning a snippet you already
 * unlocked (or just created with a password) does not ask for the password
 * again, while a reload still requires it.
 */
const decryptedSnippets = new Map<string, string>();

export function getDecryptedSnippet(storageKey: string): string | undefined {
  return decryptedSnippets.get(storageKey);
}

export function setDecryptedSnippet(storageKey: string, contents: string) {
  decryptedSnippets.set(storageKey, contents);
}
