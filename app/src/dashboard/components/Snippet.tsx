import { Copy } from "lucide-react";
import { Button } from "@/dashboard/components/ui";

/**
 * A config line or command to paste elsewhere. Lines never wrap (a wrapped command reads as two); long ones scroll
 * horizontally inside the box.
 */
export function Snippet({ text, label, onCopy }: { text: string; label: string; onCopy: (text: string) => void }) {
  return (
    <div className="flex items-start gap-2 rounded-md border border-line bg-secondary/60 p-3">
      <pre data-testid="snippet" className="min-w-0 flex-1 overflow-x-auto font-mono text-xs leading-relaxed whitespace-pre">
        {text}
      </pre>
      <Button size="sm" variant="ghost" onClick={() => onCopy(text)} aria-label={`Copy: ${label}`}>
        <Copy size={13} />
        Copy
      </Button>
    </div>
  );
}
