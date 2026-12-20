import { Clipboard, Loader2, Plus, RefreshCw } from "lucide-react";
import type { FormEvent } from "react";

import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
} from "@/components/ui/select";
import type { ExpiryOption } from "@/lib/api";
import type { CaptchaController } from "@/lib/captcha";
import { generatePassword } from "@/lib/crypto";
import { cn } from "@/lib/utils";

export type ComposerProps = {
  author: string;
  onAuthorChange: (value: string) => void;
  password: string;
  onPasswordChange: (value: string) => void;
  expiryOptions: ExpiryOption[];
  expiryIndex: number;
  onExpiryIndexChange: (index: number) => void;
  onPaste: () => void;
  isSaving: boolean;
  captcha: CaptchaController;
};

const inputClass =
  "h-9 w-full min-w-0 rounded-md border border-input bg-background/70 px-2.5 text-sm text-foreground outline-none transition-colors placeholder:text-muted-foreground/70 focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/30";

function CaptchaStatus({ captcha }: { captcha: CaptchaController }) {
  if (!captcha.enabled) {
    return null;
  }

  if (captcha.error) {
    return (
      <span className="text-destructive" title={captcha.error}>
        captcha error
      </span>
    );
  }

  if (captcha.solving) {
    return (
      <span>
        captcha solving{" "}
        {captcha.progress != null ? `${captcha.progress}%` : "…"}
      </span>
    );
  }

  if (captcha.ready) {
    return (
      <span className="text-emerald-600 dark:text-emerald-400">
        captcha ready
      </span>
    );
  }

  return <span>captcha waiting…</span>;
}

export function Composer({
  author,
  onAuthorChange,
  password,
  onPasswordChange,
  expiryOptions,
  expiryIndex,
  onExpiryIndexChange,
  onPaste,
  isSaving,
  captcha,
}: ComposerProps) {
  const pasteDisabled =
    isSaving || (captcha.enabled && (!captcha.ready || captcha.solving));

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    onPaste();
  }

  const selectedOption = expiryOptions[expiryIndex];

  return (
    <div className="absolute bottom-20 left-1/2 z-30 w-[min(30rem,calc(100%-1.5rem))] -translate-x-1/2 md:bottom-6">
      <form
        aria-label="new paste"
        onSubmit={handleSubmit}
        className="space-y-1.5 rounded-xl border border-border/70 bg-card/85 p-2.5 shadow-[0_12px_40px_-12px_rgba(0,0,0,0.35)] backdrop-blur"
      >
        <div className="flex items-center justify-between gap-2 pb-0.5">
          <span className="inline-flex items-center gap-1.5 font-mono text-xs text-muted-foreground">
            <Plus className="size-3.5 text-muted-foreground/70" />
            <span className="font-medium text-foreground/85">new paste</span>
          </span>
          <span className="truncate font-mono text-[10px] text-muted-foreground/80">
            <CaptchaStatus captcha={captcha} />
          </span>
        </div>

        <div className="flex items-center gap-2">
          <input
            aria-label="author"
            autoComplete="off"
            className={inputClass}
            maxLength={64}
            onChange={(event) => onAuthorChange(event.currentTarget.value)}
            placeholder="author (optional)"
            spellCheck={false}
            type="text"
            value={author}
          />

          <Select
            value={String(expiryIndex)}
            onValueChange={(value) => onExpiryIndexChange(Number(value))}
          >
            <SelectTrigger
              aria-label="expiry"
              className="h-9 w-[8.5rem] shrink-0 border-input bg-background/70 px-2.5 text-sm focus:ring-2 focus:ring-ring/30 focus:ring-offset-0 focus-visible:ring-0"
            >
              <span className="truncate text-left">
                {selectedOption?.label ?? "no expiry"}
              </span>
            </SelectTrigger>
            <SelectContent>
              {expiryOptions.map((option, index) => (
                <SelectItem
                  key={`${option.label}-${index}`}
                  value={String(index)}
                >
                  {option.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>

        <div className="flex items-center gap-2">
          <input
            aria-label="password"
            autoComplete="off"
            className={inputClass}
            onChange={(event) => onPasswordChange(event.currentTarget.value)}
            placeholder="password (optional)"
            spellCheck={false}
            type="password"
            value={password}
          />

          <button
            aria-label="Generate password"
            className="inline-flex size-9 shrink-0 items-center justify-center rounded-md border border-input bg-background/70 text-muted-foreground transition-colors hover:bg-accent hover:text-accent-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/30"
            onClick={() => onPasswordChange(generatePassword())}
            title="Generate password"
            type="button"
          >
            <RefreshCw className="size-4" />
          </button>

          <button
            className={cn(
              "inline-flex h-9 shrink-0 items-center justify-center gap-1.5 rounded-md px-3 text-sm font-medium transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-violet-500/40 disabled:pointer-events-none disabled:opacity-50",
              "bg-violet-600 text-white hover:bg-violet-500",
              "dark:border dark:border-violet-400/40 dark:bg-violet-500/15 dark:text-violet-200 dark:hover:bg-violet-500/25",
            )}
            disabled={pasteDisabled}
            type="submit"
          >
            {isSaving ? (
              <Loader2 className="size-4 animate-spin" />
            ) : (
              <Clipboard className="size-4" />
            )}
            <span>paste!</span>
          </button>
        </div>

        <div className="flex items-center justify-center gap-1.5 pt-0.5 font-mono text-[10px] text-muted-foreground/70">
          <span>start typing…</span>
          <span className="rounded border border-border/70 bg-muted/50 px-1">
            ctrl+s
          </span>
          <span>paste</span>
          <span className="text-muted-foreground/40">·</span>
          <span className="rounded border border-border/70 bg-muted/50 px-1">
            ctrl+i
          </span>
          <span>new</span>
        </div>
      </form>
    </div>
  );
}
