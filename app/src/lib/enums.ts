export type Tagged<T> = T extends string ? T : T extends object ? keyof T & string : never;

export function tagOf<T extends string | object>(value: T): Tagged<T> {
  return (typeof value === "string" ? value : Object.keys(value)[0]) as Tagged<T>;
}

export function payloadOf<T extends object, K extends keyof T>(value: T | string, tag: K): T[K] | undefined {
  return typeof value === "object" && value !== null && tag in value ? (value as T)[tag] : undefined;
}
