import { X } from "lucide-react"
import { Button } from "@/components/ui/button"
import { openExternalUrl, type UpdateCheck } from "@/lib/tauri"

function openLink(url: string) {
  void openExternalUrl(url).catch((error: unknown) => {
    console.error("failed to open external link", error)
  })
}

export function UpdateBanner({
  update,
  dismissedVersion,
  onDismiss,
}: {
  update: UpdateCheck | null
  dismissedVersion: string | null
  onDismiss: () => void
}) {
  if (!update?.updateAvailable || update.latestVersion === dismissedVersion) {
    return null
  }

  const downloadUrl = update.downloadUrl
  const notesUrl = update.notesUrl
  const primaryAction = downloadUrl
    ? { label: "Download", url: downloadUrl }
    : notesUrl
      ? { label: "View release", url: notesUrl }
      : null

  return (
    <div
      role="status"
      className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 border-b border-border bg-muted/40 px-6 py-2 text-sm"
    >
      <p className="min-w-0 flex-1">
        Diarvox {update.latestVersion} is available.
      </p>
      <div className="ml-auto flex shrink-0 items-center gap-1.5">
        {primaryAction && (
          <Button
            type="button"
            size="sm"
            onClick={() => openLink(primaryAction.url)}
          >
            {primaryAction.label}
          </Button>
        )}
        {downloadUrl && notesUrl && (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => openLink(notesUrl)}
          >
            Release notes
          </Button>
        )}
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          aria-label="Dismiss update notification"
          onClick={onDismiss}
        >
          <X aria-hidden="true" />
        </Button>
      </div>
    </div>
  )
}
