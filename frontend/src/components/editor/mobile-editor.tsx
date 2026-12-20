import type { ChangeEvent, MouseEvent } from "react";
import type { EditorProps } from "@/components/editor/editor-types";
import { Textarea } from "@/components/ui/textarea";

export type MobileEditorProps = EditorProps;

export function MobileEditor({
  contents,
  readOnly,
  setContents,
}: MobileEditorProps) {
  function handleEditorChange(e: ChangeEvent<HTMLTextAreaElement>) {
    setContents?.(e.currentTarget.value);
  }

  function handleEditorClick(e: MouseEvent<HTMLTextAreaElement>) {
    e.currentTarget.select();
  }

  return (
    <Textarea
      className="editor resize-none rounded-none border-0 bg-transparent px-4 pt-4 text-base font-mono outline-none focus-visible:ring-0 focus-visible:ring-offset-0"
      defaultValue={contents}
      onChange={handleEditorChange}
      readOnly={readOnly}
      spellCheck={false}
      onClick={handleEditorClick}
    />
  );
}
