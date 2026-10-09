import { Save, Trash2 } from 'lucide-react'

import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'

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
 * No close button: leaving is a decision about the user's work, so it has to be
 * an explicit choice rather than a dismiss.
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
        // Escape or an outside click means "stay", never "discard".
        if (!next && !isSaving) onCancel()
      }}
    >
      <DialogContent showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>You have unsaved changes</DialogTitle>
          <DialogDescription>
            Your settings have changed since the last save. Save them before leaving this page, or
            don&apos;t save to go back to what was saved last.
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button variant="outline" onClick={onCancel} disabled={isSaving} className="gap-1.5">
            Stay on this page
          </Button>
          <Button variant="ghost" onClick={onDontSave} disabled={isSaving} className="gap-1.5">
            <Trash2 className="h-3.5 w-3.5" />
            Don&apos;t save
          </Button>
          <Button onClick={onSave} disabled={isSaving} className="gap-1.5">
            <Save className="h-3.5 w-3.5" />
            {isSaving ? 'Saving…' : 'Save changes'}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}