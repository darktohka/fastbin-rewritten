export type EditorProps = {
  contents: string;
  readOnly?: boolean;
  language: string;

  /** Changes force a remount when the editor must adopt new external contents. */
  editorNonce?: number;
  setContents?(contents: string): void | Promise<void>;
};
