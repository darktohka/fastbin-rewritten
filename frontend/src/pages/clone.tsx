import { useEffect, useState } from "react";
import { useParams } from "wouter";

import { LoadingPage } from "@/components/common/loading-page";
import { EditorView } from "@/components/editor/editor-view";
import { fetchDocument, type StoredDocument } from "@/lib/api";
import { getDecryptedSnippet, setDecryptedSnippet } from "@/lib/decrypt-cache";
import handleKey from "@/lib/handleKey";
import { languageForExtension } from "@/lib/languages";
import { NotFoundPage } from "@/pages/not-found";

type CloneState =
  | { status: "loading" }
  | { status: "missing" }
  | {
      status: "ready";
      document: StoredDocument;
      plaintext: string | null;
    };

export function ClonePage() {
  const params = useParams<{ key: string }>();

  const { key: storageKey, extension } = handleKey(params.key ?? "");
  const extensionLanguage = languageForExtension(extension);
  const languageId = extensionLanguage?.id ?? "plain";

  const [state, setState] = useState<CloneState>({ status: "loading" });

  useEffect(() => {
    let cancelled = false;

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
          setState({ status: "ready", document, plaintext: document.contents });
          return;
        }

        const cached = getDecryptedSnippet(storageKey);
        setState({ status: "ready", document, plaintext: cached ?? null });
      })
      .catch((error) => {
        if (cancelled) {
          return;
        }

        console.error("[clone] Failed to load snippet.", error);
        setState({ status: "missing" });
      });

    return () => {
      cancelled = true;
    };
  }, [storageKey]);

  if (state.status === "loading") {
    return <LoadingPage />;
  }

  if (state.status === "missing") {
    return <NotFoundPage />;
  }

  const { document, plaintext } = state;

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
      composer
      contents={plaintext ?? ""}
      languageId={languageId}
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
    />
  );
}
