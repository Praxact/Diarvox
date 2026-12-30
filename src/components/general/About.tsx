"use client"

import { Button } from "@/components/ui/button"
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card"
import type { UpdateCheckStatus } from "@/hooks/use-update-check"
import { isTauri, openExternalUrl, type UpdateCheck } from "@/lib/tauri"

function openLink(url: string) {
  void openExternalUrl(url).catch((error: unknown) => {
    console.error("failed to open external link", error)
  })
}

type StatusLine = {
  text: string
  tone: "muted" | "error"
}

function describeStatus({
  isDesktop,
  status,
  error,
  update,
}: {
  isDesktop: boolean
  status: UpdateCheckStatus
  error: string | null
  update: UpdateCheck | null
}): StatusLine | null {
  if (!isDesktop) {
    return {
      text: "Update checks are available in the desktop app.",
      tone: "muted",
    }
  }
  if (status === "checking") {
    return { text: "Checking for updates...", tone: "muted" }
  }
  if (status === "error") {
    return { text: error ?? "Could not check for updates.", tone: "error" }
  }
  if (status !== "done" || !update) return null
  if (!update.updateAvailable) {
    return {
      text: `Diarvox ${update.currentVersion} is up to date.`,
      tone: "muted",
    }
  }
  const released = update.date ? ` Released ${update.date}.` : ""
  return {
    text: `Version ${update.latestVersion} is available.${released}`,
    tone: "muted",
  }
}

function About({
  update,
  status,
  error,
  onCheck,
}: {
  update: UpdateCheck | null
  status: UpdateCheckStatus
  error: string | null
  onCheck: () => void
}) {
  const isDesktop = isTauri()
  const checking = status === "checking"
  const statusLine = describeStatus({ isDesktop, status, error, update })
  const updateReady =
    status === "done" && update?.updateAvailable ? update : null
  const downloadUrl = updateReady?.downloadUrl ?? null
  const notesUrl = updateReady?.notesUrl ?? null
  const alternateDownloadUrl = updateReady?.alternateDownloadUrl ?? null

  return (
    <Card className="w-full">
      <CardHeader className="pb-4">
        <CardTitle className="text-base">About</CardTitle>
        <CardDescription>
          {update
            ? `Diarvox ${update.currentVersion}`
            : "Diarvox desktop app"}
        </CardDescription>
      </CardHeader>
      <CardContent className="flex flex-col gap-3">
        <div className="flex flex-wrap items-center gap-3">
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={checking || !isDesktop}
            onClick={onCheck}
          >
            {checking ? "Checking..." : "Check for updates"}
          </Button>
          {statusLine && (
            <p
              className={
                statusLine.tone === "error"
                  ? "text-sm text-destructive"
                  : "text-sm text-muted-foreground"
              }
            >
              {statusLine.text}
            </p>
          )}
        </div>
        {updateReady && (
          <div className="flex flex-wrap items-center gap-2">
            {downloadUrl ? (
              <Button
                type="button"
                size="sm"
                onClick={() => openLink(downloadUrl)}
              >
                Download
              </Button>
            ) : notesUrl ? (
              <Button
                type="button"
                size="sm"
                onClick={() => openLink(notesUrl)}
              >
                View release
              </Button>
            ) : null}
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
            {alternateDownloadUrl && (
              <Button
                type="button"
                variant="link"
                size="sm"
                onClick={() => openLink(alternateDownloadUrl)}
              >
                Download .deb instead
              </Button>
            )}
          </div>
        )}
      </CardContent>
    </Card>
  )
}

export default About
