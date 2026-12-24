import { Button } from "@/dashboard/components/ui";

/**
 * A config line or command to paste elsewhere. Lines never wrap (a wrapped command reads as two); long ones scroll
 * horizontally inside the box.
 */
export function Snippet({ text, label, onCopy }: { text: string; label: string; onCopy: (text: string) => void }) {
  return (
    <div className="grid justify-items-start gap-3">
      <pre data-testid="snippet" tabIndex={0} aria-label={label} className="in small overflow-x-auto font-code whitespace-pre">
        {text}
      </pre>
      <Button onClick={() => onCopy(text)} aria-label={`Copy: ${label}`}>
        Copy
      </Button>
    </div>
  );
}
