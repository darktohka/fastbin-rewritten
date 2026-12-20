import { useEffect, useState } from "react";
import { useParams } from "wouter";

import { LoadingContainer } from "@/components/common/loading-container";
import { LoadingPage } from "@/components/common/loading-page";
import { TheHeader } from "@/components/common/the-header";
import { DeleteSnippetAlert } from "@/components/editor/delete-snippet-alert";
import { fetchDeleteInfo } from "@/lib/api";
import { NotFoundPage } from "@/pages/not-found";

type DeleteState =
  | { status: "loading" }
  | { status: "missing" }
  | { status: "ready"; key: string };

export function DeletePage() {
  const params = useParams<{ secret: string }>();
  const secret = params.secret ?? "";
  const [state, setState] = useState<DeleteState>({ status: "loading" });

  useEffect(() => {
    let cancelled = false;

    setState({ status: "loading" });

    fetchDeleteInfo(secret)
      .then((info) => {
        if (!cancelled) {
          setState({ status: "ready", key: info.key });
        }
      })
      .catch((error) => {
        if (!cancelled) {
          console.error("[delete] Invalid delete token.", error);
          setState({ status: "missing" });
        }
      });

    return () => {
      cancelled = true;
    };
  }, [secret]);

  if (state.status === "loading") {
    return <LoadingPage />;
  }

  if (state.status === "missing") {
    return <NotFoundPage />;
  }

  return (
    <main className="relative min-h-dvh">
      <TheHeader items={[]} />
      <LoadingContainer />
      <DeleteSnippetAlert snippetKey={state.key} token={secret} />
    </main>
  );
}
