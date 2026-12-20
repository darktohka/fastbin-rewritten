import { loader } from "@monaco-editor/react";
import type { editor } from "monaco-editor";
import * as monaco from "monaco-editor";
import EditorWorker from "monaco-editor/editor/editor.worker?worker";
import CssWorker from "monaco-editor/language/css/css.worker?worker";
import HtmlWorker from "monaco-editor/language/html/html.worker?worker";
import JsonWorker from "monaco-editor/language/json/json.worker?worker";
import TsWorker from "monaco-editor/language/typescript/ts.worker?worker";

// Bundle Monaco locally (no CDN); the loader reuses this exact namespace.
loader.config({ monaco });

self.MonacoEnvironment = {
  getWorker(_workerId: string, label: string): Worker {
    switch (label) {
      case "json":
        return new JsonWorker();
      case "css":
      case "scss":
      case "less":
        return new CssWorker();
      case "html":
      case "handlebars":
      case "razor":
        return new HtmlWorker();
      case "typescript":
      case "javascript":
        return new TsWorker();
      default:
        return new EditorWorker();
    }
  },
};

const tscLanguage: monaco.languages.IMonarchLanguage = {
  tokenizer: {
    root: [
      // events
      [/#.+/, "number"],

      // commands
      [/<([A-Z0-9+-]{3})/, "tag"],

      // arguments
      [/[V0-9][0-9]{3}/, "attribute.value"],

      // comments
      [/\/\/.+/, "comment"],
    ],
  },
};

export function initializeMonaco() {
  // add Cave Story TSC support
  monaco.languages.register({ id: "tsc" });
  monaco.languages.setMonarchTokensProvider("tsc", tscLanguage);

  // change TypeScript defaults
  monaco.typescript.typescriptDefaults.setDiagnosticsOptions({
    noSemanticValidation: true,
    noSyntaxValidation: true,
    noSuggestionDiagnostics: true,
  });
}

export function registerEditorActions(
  editorInstance: editor.IStandaloneCodeEditor,
) {
  editorInstance.addAction({
    id: "fastbin.toggleWordWrap",
    label: "Toggle Word Wrap",
    keybindings: [monaco.KeyMod.Alt | monaco.KeyCode.KeyZ],
    run: (ed) => {
      const wordWrap = ed.getOption(monaco.editor.EditorOption.wordWrap);
      ed.updateOptions({ wordWrap: wordWrap === "on" ? "off" : "on" });
    },
  });
}
