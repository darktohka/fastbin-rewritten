import { useEffect, useState } from "react";
import { useParams, useSearch } from "wouter";

import { LoadingPage } from "@/components/common/loading-page";
import { EditorView } from "@/components/editor/editor-view";
import { fetchDocument, type StoredDocument } from "@/lib/api";
import { takeCreatedSnippet } from "@/lib/created-snippet";
import { getDecryptedSnippet, setDecryptedSnippet } from "@/lib/decrypt-cache";
import handleKey from "@/lib/handleKey";
import { languageForExtension } from "@/lib/languages";
import { NotFoundPage } from "@/pages/not-found";

type SnippetState =
  | { status: "loading" }
  | { status: "missing" }
  | {
      status: "ready";
      document: StoredDocument;
      plaintext: string | null;
      languageId: string;
    };

export function SnippetPage() {
  const params = useParams<{ key: string }>();
  const search = useSearch();

  const { key: storageKey, extension } = handleKey(params.key ?? "");
  const extensionLanguage = languageForExtension(extension);
  const languageId = extensionLanguage?.id ?? "plain";

  const [deleteToken, setDeleteToken] = useState<string | undefined>(
    () => new URLSearchParams(search).get("secret") ?? undefined,
  );
  const [state, setState] = useState<SnippetState>({ status: "loading" });

  // Capture ?secret=… once per snippet, then strip it from the URL while the
  // token stays in memory for this page view (old behaviour).
  useEffect(() => {
    const secret =
      new URLSearchParams(window.location.search).get("secret") ?? undefined;

    setDeleteToken(secret);

    if (secret) {
      window.history.replaceState(null, "", `/${storageKey}`);
    }
  }, [storageKey]);

  useEffect(() => {
    let cancelled = false;

    const handoff = takeCreatedSnippet(storageKey);

    if (handoff) {
      setDeleteToken(handoff.secret);
      setState({
        status: "ready",
        document: {
          ok: true,
          contents: handoff.contents,
          encrypted: false,
          author: handoff.author,
          createdAt: Date.now(),
          expiresAt: handoff.expiresAt,
        },
        plaintext: handoff.contents,
        languageId: handoff.languageId,
      });
      return;
    }

    setState({ status: "loading" });

    fetchDocument(storageKey)
      .then((document) => {
        if (cancelled) {
          return;
        }

        if (!document) {
          setState({ status: "missing" });
          return;
        }

        if (!document.encrypted) {
          setState({
            status: "ready",
            document,
            plaintext: document.contents,
            languageId,
          });
          return;
        }

        const cached = getDecryptedSnippet(storageKey);

        setState({
          status: "ready",
          document,
          plaintext: cached ?? null,
          languageId,
        });
      })
      .catch((error) => {
        if (cancelled) {
          return;
        }

        console.error("[snippet] Failed to load snippet.", error);
        setState({ status: "missing" });
      });

    return () => {
      cancelled = true;
    };
  }, [storageKey, languageId]);

  if (state.status === "loading") {
    return <LoadingPage />;
  }

  if (state.status === "missing") {
    return <NotFoundPage />;
  }

  const { document, plaintext, languageId: documentLanguage } = state;

  function handleUnlock(decrypted: string) {
    setDecryptedSnippet(storageKey, decrypted);
    setState((previous) =>
      previous.status === "ready"
        ? { ...previous, plaintext: decrypted }
        : previous,
    );
  }

  return (
    <EditorView
      key={storageKey}
      author={document.author}
      contents={plaintext ?? ""}
      deleteToken={deleteToken}
      expiresAt={document.expiresAt}
      languageId={documentLanguage}
      locked={
        document.encrypted && plaintext === null
          ? {
              storageKey,
              ciphertext: document.contents,
              crypto: document.crypto,
              onUnlock: handleUnlock,
            }
          : undefined
      }
      readOnly
      snippetKey={storageKey}
    />
  );
}
