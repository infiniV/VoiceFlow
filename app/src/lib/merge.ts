function isPlain(v: unknown): v is Record<string, unknown> {
  return v !== null && typeof v === "object" && !Array.isArray(v);
}

function isVariant(v: Record<string, unknown>): boolean {
  const keys = Object.keys(v);
  return keys.length === 1 && /^[A-Z]/.test(keys[0]);
}

export function deepMerge<T>(base: T, patch: unknown): T {
  if (patch === undefined) return base;
  if (!isPlain(patch) || !isPlain(base) || isVariant(patch)) return patch as T;
  const out: Record<string, unknown> = { ...base };
  for (const [k, v] of Object.entries(patch)) out[k] = deepMerge(out[k], v);
  return out as T;
}

export function getPath(obj: unknown, path: string): unknown {
  return path.split(".").reduce<unknown>((o, k) => (isPlain(o) ? o[k] : undefined), obj);
}

export function setPath<T>(obj: T, path: string, value: unknown): T {
  const [head, ...rest] = path.split(".");
  const cur: Record<string, unknown> = isPlain(obj) ? obj : {};
  return { ...cur, [head]: rest.length ? setPath(cur[head], rest.join("."), value) : value } as T;
}
