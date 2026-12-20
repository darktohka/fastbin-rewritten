import { Editor as MonacoEditor } from "@monaco-editor/react";
import { useTheme } from "next-themes";

import type { EditorProps } from "@/components/editor/editor-types";
import { initializeMonaco, registerEditorActions } from "@/lib/monaco";

export function MonacoEditorPanel({
  contents,
  readOnly,
  language,
  setContents,
}: EditorProps) {
  const { resolvedTheme } = useTheme();

  function handleEditorChange(value: string | undefined) {
    setContents?.(value ?? "");
  }

  return (
    <MonacoEditor
      language={language}
      value={contents}
      onChange={handleEditorChange}
      theme={resolvedTheme === "dark" ? "vs-dark" : "light"}
      className="editor"
      options={{
        fontFamily: "var(--font-geist-mono)",
        fontLigatures: true,
        lineHeight: 22,
        readOnly,
        // The composer floats over the editor; do not reserve page space.
        padding: { top: 16, bottom: 16 },
      }}
      onMount={(editorInstance) => {
        initializeMonaco();
        registerEditorActions(editorInstance);
      }}
    />
  );
}
