import type { Fix as How } from "@/lib/bindings";
import { Snippet } from "@/dashboard/components/Snippet";

/** What to do about something this desktop lacks: lines or a command to copy, a page to read, or where to look. */
export function Fix({ fix }: { fix: How }) {
  const text = fix.Snippet?.text ?? fix.Command?.cmd;
  if (text) {
    const label = (fix.Snippet ?? fix.Command)!.label;
    return (
      <>
        <p className="small mb-2">
          {label}
          {fix.Command?.needs_root && " It asks for your administrator password."}
        </p>
        <Snippet text={text} label={label} />
      </>
    );
  }
  if (fix.Link) {
    return (
      <a href={fix.Link.url} target="_blank" rel="noreferrer" className="small">
        {fix.Link.label}
      </a>
    );
  }
  // The app cannot open the system's own settings, so it says where to look.
  return <p className="small">{fix.OpenSettings?.label}</p>;
}
