import { useState } from "react";
import type { Chord, Language, ModelRow_Serialize, Settings_Deserialize, Settings_Serialize } from "@/lib/bindings";
import { ChordInput } from "@/dashboard/components/ChordInput";
import { Button, Field, Option, Select } from "@/dashboard/components/ui";
import { languages } from "@/dashboard/routes/settingsFields";

const names = new Intl.DisplayNames(["en"], { type: "language", fallback: "none" });

/** The name of a language, or null for what is not one, as in an imported model's list. */
export function languageName(code: string): string | null {
  try {
    return names.of(code) ?? null;
  } catch {
    return null;
  }
}

const codeOf = (l: Language) => (l === "Auto" ? "Auto" : l.Code);
const toLanguage = (code: string): Language => (code === "Auto" ? "Auto" : { Code: code });

export function Languages({ settings, model, save, onKey, ...rest }: { settings: Settings_Serialize; model: ModelRow_Serialize | undefined; save: (p: Settings_Deserialize) => void; onKey: (c: Chord | null) => void; label: string; hidden: boolean }) {
  const { language, alt_language } = settings.stt;
  const key = settings.hotkeys.language_hold;
  const [open, setOpen] = useState(key !== null);
  const known = model?.spec.languages.filter((c) => languageName(c)) ?? [];
  const only = known.length === 1 ? languageName(known[0]) : null;
  const help = only
    ? `Your speech model only knows ${only}. Another one may know yours.`
    : language === "Auto"
      ? "It works out which one you're using."
      : `Always ${languageName(language.Code) ?? language.Code}${key ? ", except with the second key" : ""}.`;

  const list = (value: Language) =>
    [...new Set([...(known.length ? known : languages), ...(value === "Auto" ? [] : [value.Code])])]
      .map((code) => [code, languageName(code) ?? code])
      .sort(([, a], [, b]) => a.localeCompare(b))
      .map(([code, name]) => (
        <option key={code} value={code}>
          {name}
        </option>
      ));

  const panel = open && (
    <div className="grid gap-4" id="languages-panel">
      <Field label="Language" className="max-w-72">
        <Select value={codeOf(language)} onChange={(e) => save({ stt: { language: toLanguage(e.target.value) } })} className="w-full">
          <option value="Auto">Work it out each time</option>
          {list(language)}
        </Select>
      </Field>
      {(language !== "Auto" || key) && (
        <div className="grid gap-4 sm:grid-cols-2">
          <Field label="Second language">
            <Select value={codeOf(alt_language)} onChange={(e) => save({ stt: { alt_language: toLanguage(e.target.value) } })} className="w-full">
              <option value="Auto">Work it out each time</option>
              {list(alt_language)}
            </Select>
          </Field>
          <div className="field">
            <span>Its own talk key</span>
            <ChordInput label="Key for your second language" value={key} onChange={onKey} />
          </div>
        </div>
      )}
    </div>
  );
  return (
    <Option data-row="languages" {...rest} help={help} below={panel}>
      <Button aria-label="Change the languages you speak" aria-expanded={open} onClick={() => setOpen(!open)}>
        {open ? "Done" : "Change"}
      </Button>
    </Option>
  );
}
