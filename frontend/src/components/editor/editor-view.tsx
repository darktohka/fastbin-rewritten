import { Code, Copy, Save, Trash } from "lucide-react";
import { useCallback, useEffect, useRef, useState } from "react";
import { useHotkeys } from "react-hotkeys-hook";
import { toast } from "sonner";
import { useLocation } from "wouter";

import { type NavigationItem, TheHeader } from "@/components/common/the-header";
import { Composer } from "@/components/editor/composer";
import { Editor } from "@/components/editor/editor";
import { UnlockCard } from "@/components/editor/unlock-card";
import { ApiError, type DocumentCrypto, type ExpiryOption } from "@/lib/api";
import { useCaptchaController } from "@/lib/captcha";
import { useAppConfig } from "@/lib/config";
import { rememberCreatedSnippet } from "@/lib/created-snippet";
import { setDecryptedSnippet } from "@/lib/decrypt-cache";
import { keyWithExtension, upload } from "@/lib/upload";

export type LockedDocument = {
  storageKey: string;
  ciphertext: string;
  crypto?: DocumentCrypto;
  onUnlock(plaintext: string): void;
};

export type EditorViewProps = {
  contents?: string;
  languageId: string;
  readOnly?: boolean;
  snippetKey?: string;
  deleteToken?: string;
  author?: string | null;
  expiresAt?: number | null;
  /** Editable composer mode (home and clone pages). */
  composer?: boolean;
  /** Encrypted snippet that still needs its password. */
  locked?: LockedDocument;
};

async function copyToClipboard(text: string) {
  try {
    await navigator.clipboard.writeText(text);
  } catch (error) {
    console.error("[clipboard] Failed to copy.", error);
    toast.error("Could not copy to the clipboard.");
  }
}

export function EditorView({
  contents,
  languageId,
  readOnly,
  snippetKey,
  deleteToken,
  author,
  expiresAt,
  composer,
  locked,
}: EditorViewProps) {
  const { expiryOptions } = useAppConfig();
  const captcha = useCaptchaController();
  const [, navigate] = useLocation();

  const [documentLanguage, setDocumentLanguageState] = useState(languageId);
  const documentLanguageRef = useRef(languageId);

  const documentContents = useRef(contents ?? "");
  const [editorSeed, setEditorSeed] = useState({
    contents: contents ?? "",
    nonce: 0,
  });

  const [isSaving, setIsSaving] = useState(false);
  const isSavingRef = useRef(false);
  const [hasDraftContent, setHasDraftContent] = useState(
    () => (contents?.length ?? 0) > 0,
  );

  const [authorInput, setAuthorInput] = useState("");
  const [password, setPassword] = useState("");
  const [expiryIndex, setExpiryIndex] = useState(() => {
    const index = expiryOptions.findIndex((option) => option.seconds === null);
    return Math.max(index, 0);
  });

  const composerVisible = Boolean(composer) && !locked;
  const effectiveReadOnly = Boolean(readOnly) || Boolean(locked);
  const effectiveSnippetKey = snippetKey ?? "";
  const clonePath = effectiveSnippetKey
    ? `/clone/${keyWithExtension(effectiveSnippetKey, documentLanguage)}`
    : "";

  const lastContentsProp = useRef(contents);

  useEffect(() => {
    if (contents === undefined) {
      return;
    }

    if (contents === lastContentsProp.current) {
      return;
    }

    lastContentsProp.current = contents;
    documentContents.current = contents;
    setHasDraftContent(contents.length > 0);
    setEditorSeed((previous) => ({
      contents,
      nonce: previous.nonce + 1,
    }));
  }, [contents]);

  function setDocumentLanguage(next: string) {
    documentLanguageRef.current = next;
    setDocumentLanguageState(next);
  }

  function setDocumentContents(next: string) {
    documentContents.current = next;
    setHasDraftContent(next.length > 0);
  }

  const save = useCallback(async () => {
    if (isSavingRef.current || !composerVisible) {
      return;
    }

    const draft = documentContents.current;

    if (!draft.length) {
      toast.error("Nothing to paste yet. Start typing first.");
      return;
    }

    isSavingRef.current = true;
    setIsSaving(true);

    const usedPassword = password.length > 0;
    const trimmedAuthor = authorInput.trim();

    try {
      let captchaToken: string | null = null;

      if (captcha.enabled) {
        if (!captcha.ready) {
          throw new Error(
            captcha.error
              ? `Captcha is unavailable: ${captcha.error}`
              : "Captcha is still solving. Please wait a moment.",
          );
        }

        captchaToken = captcha.takeToken();

        if (!captchaToken) {
          throw new Error(
            "Captcha token is not ready yet. Please wait a moment and try again.",
          );
        }
      }

      const expiry: ExpiryOption | undefined = expiryOptions[expiryIndex];

      const result = await upload({
        contents: draft,
        languageId: documentLanguageRef.current,
        author: trimmedAuthor || undefined,
        expiresIn: expiry?.seconds ?? undefined,
        password: usedPassword ? password : undefined,
        captchaToken,
      });

      if (usedPassword) {
        setDecryptedSnippet(result.storageKey, draft);
      }

      rememberCreatedSnippet({
        storageKey: result.storageKey,
        contents: draft,
        languageId: documentLanguageRef.current,
        author: trimmedAuthor || null,
        expiresAt: result.expiresAt,
        secret: result.secret,
      });

      const copyUrl = `${window.location.origin}/${result.key}`;

      navigate(`/${result.storageKey}`, { replace: true });

      toast.success("Snippet created", {
        duration: Number.POSITIVE_INFINITY,
        description: copyUrl,
        action: {
          label: "Copy URL",
          onClick: () => void copyToClipboard(copyUrl),
        },
      });

      if (usedPassword) {
        toast.warning("Password not stored", {
          duration: Number.POSITIVE_INFINITY,
          description:
            "This paste is encrypted in your browser. The password is not stored and cannot be recovered.",
          action: {
            label: "Copy password",
            onClick: () => void copyToClipboard(password),
          },
        });
      }
    } catch (error) {
      console.error("[upload] Failed to create snippet.", error);

      if (
        captcha.enabled &&
        error instanceof ApiError &&
        error.status === 403
      ) {
        toast.error("Captcha verification failed. Please try again.");
        captcha.reset();
      } else {
        toast.error(
          `Failed to create snippet. Error: ${
            error instanceof Error ? error.message : String(error)
          }`,
        );
      }
    } finally {
      isSavingRef.current = false;
      setIsSaving(false);
    }
  }, [
    authorInput,
    captcha,
    composerVisible,
    expiryIndex,
    expiryOptions,
    navigate,
    password,
  ]);

  useHotkeys(
    "ctrl+s",
    (event) => {
      event.preventDefault();
      void save();
    },
    {
      enabled: composerVisible && !isSaving,
      enableOnFormTags: true,
      enableOnContentEditable: true,
      preventDefault: true,
    },
  );

  useHotkeys(
    "ctrl+i",
    (event) => {
      event.preventDefault();
      navigate("/");
    },
    {
      enableOnFormTags: true,
      enableOnContentEditable: true,
      preventDefault: true,
    },
  );

  useHotkeys(
    "ctrl+shift+c",
    (event) => {
      event.preventDefault();
      if (clonePath) {
        navigate(clonePath);
      }
    },
    {
      enabled: Boolean(clonePath),
      enableOnFormTags: true,
      enableOnContentEditable: true,
      preventDefault: true,
    },
  );

  useHotkeys(
    "ctrl+shift+r",
    (event) => {
      event.preventDefault();
      if (effectiveSnippetKey) {
        window.open(
          `/raw/${effectiveSnippetKey}`,
          "_blank",
          "noopener,noreferrer",
        );
      }
    },
    {
      enabled: Boolean(effectiveSnippetKey),
      enableOnFormTags: true,
      enableOnContentEditable: true,
      preventDefault: true,
    },
  );

  // Unsaved-work guard: only while composing and before a paste is created.
  useEffect(() => {
    if (!composerVisible) {
      return;
    }

    const handleBeforeUnload = (event: BeforeUnloadEvent) => {
      if (isSavingRef.current) {
        return;
      }
      if (!hasDraftContent) {
        return;
      }
      event.preventDefault();
    };

    window.addEventListener("beforeunload", handleBeforeUnload);

    return () => {
      window.removeEventListener("beforeunload", handleBeforeUnload);
    };
  }, [composerVisible, hasDraftContent]);

  const navigation: NavigationItem[] = [
    ...(composerVisible
      ? [
          {
            tooltip: "Paste (ctrl+s)",
            icon: <Save />,
            onClick: save,
            pending: isSaving,
          },
        ]
      : []),

    ...(effectiveSnippetKey
      ? [
          {
            tooltip: "Clone (ctrl+shift+c)",
            icon: <Copy />,
            url: clonePath,
          },
          {
            tooltip: "Raw (ctrl+shift+r)",
            icon: <Code />,
            url: `/raw/${effectiveSnippetKey}`,
            external: true,
          },
        ]
      : []),

    ...(deleteToken
      ? [
          {
            tooltip: "Delete",
            icon: <Trash />,
            url: `/delete/${deleteToken}`,
          },
        ]
      : []),
  ];

  return (
    <main className="relative min-h-dvh">
      <TheHeader
        author={author}
        displayLanguages
        documentLanguage={documentLanguage}
        expiresAt={expiresAt}
        items={navigation}
        setDocumentLanguage={setDocumentLanguage}
      />

      {locked ? (
        <UnlockCard
          ciphertext={locked.ciphertext}
          crypto={locked.crypto}
          onUnlock={locked.onUnlock}
          storageKey={locked.storageKey}
        />
      ) : (
        <Editor
          contents={editorSeed.contents}
          editorNonce={editorSeed.nonce}
          language={documentLanguage}
          readOnly={effectiveReadOnly}
          setContents={setDocumentContents}
        />
      )}

      {composerVisible ? (
        <Composer
          author={authorInput}
          captcha={captcha}
          expiryIndex={expiryIndex}
          expiryOptions={expiryOptions}
          isSaving={isSaving}
          onAuthorChange={setAuthorInput}
          onExpiryIndexChange={setExpiryIndex}
          onPasswordChange={setPassword}
          onPaste={() => void save()}
          password={password}
        />
      ) : null}
    </main>
  );
}
