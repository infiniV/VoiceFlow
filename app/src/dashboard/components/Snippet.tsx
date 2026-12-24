import { useCallback } from "react";
import { copyText, errorMessage } from "@/lib/platform";
import { Button, useToast } from "@/dashboard/components/ui";

/** Copies a text and says so. */
export function useCopy(): (text: string) => Promise<void> {
  const toast = useToast();
  return useCallback(
    async (text) => {
      try {
        await copyText(text);
        toast.push("Copied");
      } catch (e) {
        toast.push(errorMessage(e), { tone: "error" });
      }
    },
    [toast],
  );
}

/**
 * A config line or command to paste elsewhere. Lines never wrap (a wrapped command reads as two); long ones scroll
 * horizontally inside the box.
 */
export function Snippet({ text, label }: { text: string; label: string }) {
  const copy = useCopy();
  return (
    <div className="grid justify-items-start gap-3">
      <pre data-testid="snippet" tabIndex={0} aria-label={label} className="in small overflow-x-auto font-code whitespace-pre">
        {text}
      </pre>
      <Button onClick={() => void copy(text)} aria-label={`Copy: ${label}`}>
        Copy
      </Button>
    </div>
  );
}
