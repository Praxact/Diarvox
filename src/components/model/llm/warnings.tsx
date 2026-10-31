import { TriangleAlert } from 'lucide-react'
import { Alert, AlertDescription, AlertTitle } from '@/components/ui/alert'

export function LlmWarnings({ warnings }: { warnings: string[] }) {
  if (warnings.length === 0) return null

  return (
    <Alert variant="destructive">
      <TriangleAlert />
      <AlertTitle>Check the cleanup settings</AlertTitle>
      <AlertDescription>
        <ul className="list-disc pl-4">
          {warnings.map((warning) => (
            <li key={warning}>{warning}</li>
          ))}
        </ul>
      </AlertDescription>
    </Alert>
  )
}
