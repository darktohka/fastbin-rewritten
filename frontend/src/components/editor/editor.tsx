import checkMobile from "ismobilejs";
import { lazy, Suspense, useEffect, useState } from "react";

import { LoadingContainer } from "@/components/common/loading-container";
import type { EditorProps } from "@/components/editor/editor-types";
import { MobileEditor } from "@/components/editor/mobile-editor";

const MonacoEditorPanel = lazy(async () => {
  const module = await import("@/components/editor/monaco-editor-panel");
  return { default: module.MonacoEditorPanel };
});

export type { EditorProps } from "@/components/editor/editor-types";

export function Editor(props: EditorProps) {
  const [isMobile, setIsMobile] = useState<boolean | null>(null);

  useEffect(() => {
    setIsMobile(checkMobile(window.navigator).any);
  }, []);

  if (isMobile === null) {
    return <LoadingContainer />;
  }

  if (isMobile) {
    return <MobileEditor key={props.editorNonce} {...props} />;
  }

  return (
    <Suspense fallback={<LoadingContainer />}>
      <MonacoEditorPanel key={props.editorNonce} {...props} />
    </Suspense>
  );
}
