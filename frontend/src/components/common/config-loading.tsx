import { Loader2 } from "lucide-react";

export function ConfigLoading() {
  return (
    <div className="flex min-h-dvh flex-col items-center justify-center gap-4 bg-background text-muted-foreground">
      <div className="font-mono text-2xl font-semibold tracking-tight text-foreground">
        fastbin
      </div>
      <div className="flex items-center gap-2 text-sm">
        <Loader2 className="size-4 animate-spin" />
        <span>loading…</span>
      </div>
    </div>
  );
}
