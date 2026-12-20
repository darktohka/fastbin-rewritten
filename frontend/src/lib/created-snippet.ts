/**
 * Hand-off for snippets created during this page view.
 *
 * The URL after a paste deliberately has no extension (like the old app), and
 * the plaintext of encrypted snippets must not be fetched back from the API.
 * This in-memory record lets the snippet route render the just-created
 * contents instantly (read-only, with the delete token) without a round trip.
 */
export interface CreatedSnippet {
  storageKey: string;
  contents: string;
  languageId: string;
  author: string | null;
  expiresAt: number | null;
  secret: string;
}

let latest: CreatedSnippet | null = null;

export function rememberCreatedSnippet(snippet: CreatedSnippet) {
  latest = snippet;
}

/** Consumes the hand-off if it belongs to `storageKey`. */
export function takeCreatedSnippet(storageKey: string): CreatedSnippet | null {
  if (latest && latest.storageKey === storageKey) {
    const snippet = latest;
    latest = null;
    return snippet;
  }

  return null;
}
