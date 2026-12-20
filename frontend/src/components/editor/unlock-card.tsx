import { Loader2, Lock } from "lucide-react";
import { type FormEvent, useEffect, useRef, useState } from "react";

import { Button } from "@/components/ui/button";
import type { DocumentCrypto } from "@/lib/api";
import { decryptText } from "@/lib/crypto";

export type UnlockCardProps = {
  storageKey: string;
  ciphertext: string;
  crypto?: DocumentCrypto;
  onUnlock(plaintext: string): void;
};

export function UnlockCard({
  storageKey,
  ciphertext,
  crypto,
  onUnlock,
}: UnlockCardProps) {
  const [password, setPassword] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const passwordRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    passwordRef.current?.focus();
  }, []);

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();

    if (busy) {
      return;
    }

    if (!password) {
      setError("Enter the password to unlock this snippet.");
      return;
    }

    setBusy(true);
    setError(null);

    try {
      const plaintext = await decryptText(password, ciphertext, crypto);
      onUnlock(plaintext);
    } catch (err) {
      setError(
        err instanceof Error ? err.message : "Failed to unlock the snippet.",
      );
      setPassword("");
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="editor z-30 flex items-center justify-center px-4">
      <form
        className="w-full max-w-sm rounded-xl border bg-card/90 p-6 shadow-lg backdrop-blur-md"
        onSubmit={handleSubmit}
      >
        <div className="flex flex-col items-center gap-3 text-center">
          <span className="flex size-11 items-center justify-center rounded-full border border-border/70 bg-muted/60">
            <Lock className="size-5 text-muted-foreground" />
          </span>
          <div className="space-y-1">
            <h1 className="text-base font-semibold">Password protected</h1>
            <p className="text-sm text-muted-foreground">
              Snippet{" "}
              <span className="font-mono text-xs text-foreground/80">
                {storageKey}
              </span>{" "}
              is encrypted. Enter its password to unlock it.
            </p>
          </div>
        </div>

        <div className="mt-5 space-y-2">
          <input
            aria-label="password"
            autoComplete="current-password"
            className="h-10 w-full rounded-md border border-input bg-background/70 px-3 text-sm outline-none transition-colors placeholder:text-muted-foreground/70 focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30"
            disabled={busy}
            onChange={(event) => setPassword(event.currentTarget.value)}
            placeholder="password"
            ref={passwordRef}
            type="password"
            value={password}
          />

          {error ? (
            <p className="text-sm text-destructive" role="alert">
              {error}
            </p>
          ) : null}

          <Button className="w-full" disabled={busy} type="submit">
            {busy ? <Loader2 className="size-4 animate-spin" /> : null}
            {busy ? "Unlocking…" : "Unlock"}
          </Button>
        </div>
      </form>
    </div>
  );
}
