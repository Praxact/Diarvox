import { CircleAlert, Save } from "lucide-react"

import { Button } from "@/components/ui/button"
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog"

export interface UnsavedChangesDialogProps {
  open: boolean
  isSaving: boolean
  /** Persist the in-flight settings, then continue to the pending page. */
  onSave: () => void
  /** Throw away the in-flight settings, keep what was saved last, then continue. */
  onDontSave: () => void
  /** Stay put and leave the settings untouched. */
  onCancel: () => void
}

/**
 * Guards a page change while settings hold unsaved edits.
 *
 * Closing the dialog (X, Escape, or an outside click) always means "stay".
 * Only the explicit Save and Discard actions leave the page.
 */
export function UnsavedChangesDialog({
  open,
  isSaving,
  onSave,
  onDontSave,
  onCancel,
}: UnsavedChangesDialogProps) {
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        // Escape, an outside click, or the close button means "stay", never "discard".
        if (!next && !isSaving) onCancel()
      }}
    >
      <DialogContent className="sm:max-w-md" showCloseButton={!isSaving}>
        <DialogHeader>
          <div className="flex items-center gap-2">
            <CircleAlert className="size-4 text-muted-foreground" aria-hidden />
            <DialogTitle>Unsaved changes</DialogTitle>
          </div>
          <DialogDescription>
            Save changes before leaving this page. Unsaved edits will be lost.
          </DialogDescription>
        </DialogHeader>
        <DialogFooter className="sm:-mx-6 sm:-mb-6">
          <Button
            variant="outline"
            size="sm"
            onClick={onCancel}
            disabled={isSaving}
          >
            Keep editing
          </Button>
          <Button
            variant="ghost"
            size="sm"
            onClick={onDontSave}
            disabled={isSaving}
            className="text-destructive hover:bg-destructive/10 hover:text-destructive focus-visible:border-destructive/40 focus-visible:ring-destructive/20"
          >
            Discard changes
          </Button>
          <Button
            size="sm"
            onClick={onSave}
            disabled={isSaving}
            className="gap-1.5"
          >
            <Save data-icon="inline-start" aria-hidden />
            {isSaving ? "Saving…" : "Save changes"}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
