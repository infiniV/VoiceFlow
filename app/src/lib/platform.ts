import { convertFileSrc } from "@tauri-apps/api/core";

type Picker = (opts: { title: string; extensions: string[] }) => Promise<string | null>;

let picker: Picker = async ({ title, extensions }) => {
  const { open } = await import("@tauri-apps/plugin-dialog");
  const picked = await open({ title, multiple: false, directory: false, filters: [{ name: title, extensions }] });
  return typeof picked === "string" ? picked : null;
};

export function setPicker(p: Picker): void {
  picker = p;
}

export function pickFile(title: string, extensions: string[]): Promise<string | null> {
  return picker({ title, extensions });
}

type Saver = (opts: { title: string; name: string }) => Promise<string | null>;

let saver: Saver = async ({ title, name }) => {
  const { save } = await import("@tauri-apps/plugin-dialog");
  return save({ title, defaultPath: name });
};

export function setSaver(s: Saver): void {
  saver = s;
}

/** Asks where a new file goes. `null`: the user changed their mind. */
export function saveFile(title: string, name: string): Promise<string | null> {
  return saver({ title, name });
}

export async function copyText(text: string): Promise<void> {
  await navigator.clipboard.writeText(text);
}

export function fileSrc(path: string): string {
  try {
    return convertFileSrc(path);
  } catch {
    return "";
  }
}

export function errorMessage(e: unknown): string {
  if (typeof e === "string") return e;
  if (e && typeof e === "object" && "message" in e) return String((e as { message: unknown }).message);
  return "Something went wrong";
}
