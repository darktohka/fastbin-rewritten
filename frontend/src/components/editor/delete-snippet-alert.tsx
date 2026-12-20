import { type MouseEvent, useRef, useState } from "react";
import { toast } from "sonner";
import { useLocation } from "wouter";

import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "@/components/ui/alert-dialog";
import { deleteDocument } from "@/lib/api";

export type DeleteSnippetAlertProps = {
  snippetKey: string;
  token: string;
};

export function DeleteSnippetAlert({
  snippetKey,
  token,
}: DeleteSnippetAlertProps) {
  const [requestInProgress, setRequestInProgress] = useState(false);
  const busyRef = useRef(false);
  const [, navigate] = useLocation();

  function handleOpenChange(open: boolean) {
    if (!open && !busyRef.current) {
      navigate(`/${snippetKey}`);
    }
  }

  async function handleActionClick(event: MouseEvent<HTMLButtonElement>) {
    // Keep the dialog open until the request finishes.
    event.preventDefault();

    if (busyRef.current) {
      return;
    }

    busyRef.current = true;
    setRequestInProgress(true);

    try {
      await deleteDocument(token);
      toast.success("Snippet deleted successfully!");
    } catch (err) {
      console.error(err);
      toast.error("An error occurred while deleting the snippet.");
    } finally {
      busyRef.current = false;
      setRequestInProgress(false);
      navigate("/");
    }
  }

  return (
    <AlertDialog defaultOpen onOpenChange={handleOpenChange}>
      <AlertDialogContent
        onEscapeKeyDown={(event) => {
          if (busyRef.current) {
            event.preventDefault();
          }
        }}
      >
        <AlertDialogHeader>
          <AlertDialogTitle>Delete Snippet?</AlertDialogTitle>
          <AlertDialogDescription>
            Are you sure you want to delete the snippet{" "}
            <a
              href={`/${snippetKey}`}
              target="_blank"
              rel="noreferrer"
              className="font-bold text-blue-500 underline-offset-4 hover:underline"
            >
              {snippetKey}
            </a>
            ? This action is irreversible.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel disabled={requestInProgress}>
            Cancel
          </AlertDialogCancel>
          <AlertDialogAction
            onClick={handleActionClick}
            disabled={requestInProgress}
          >
            Continue
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  );
}
