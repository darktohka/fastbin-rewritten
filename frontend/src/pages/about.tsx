import { useEffect, useState } from "react";

import { LoadingPage } from "@/components/common/loading-page";
import { EditorView } from "@/components/editor/editor-view";
import { fetchReadme } from "@/lib/api";
import { NotFoundPage } from "@/pages/not-found";

type AboutState =
  | { status: "loading" }
  | { status: "missing" }
  | { status: "ready"; readme: string };

export function AboutPage() {
  const [state, setState] = useState<AboutState>({ status: "loading" });

  useEffect(() => {
    let cancelled = false;

    fetchReadme()
      .then((readme) => {
        if (!cancelled) {
          setState({ status: "ready", readme });
        }
      })
      .catch((error) => {
        if (!cancelled) {
          console.error("[about] Failed to load README.", error);
          setState({ status: "missing" });
        }
      });

    return () => {
      cancelled = true;
    };
  }, []);

  if (state.status === "loading") {
    return <LoadingPage />;
  }

  if (state.status === "missing") {
    return <NotFoundPage />;
  }

  return <EditorView contents={state.readme} languageId="markdown" readOnly />;
}
