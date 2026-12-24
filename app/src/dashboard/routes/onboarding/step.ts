/** The step of an unfinished setup. Closing the window destroys the page, so it is kept outside it, per data folder. */
export type Step = 0 | 1 | 2;

const KEY = "setup-step";
type Saved = { dir: string; step: Step };

export function savedStep(dir: string): Step {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "null") as Saved | null;
    return saved?.dir === dir && [0, 1, 2].includes(saved.step) ? saved.step : 0;
  } catch {
    return 0;
  }
}

export function saveStep(dir: string, step: Step): void {
  try {
    localStorage.setItem(KEY, JSON.stringify({ dir, step } satisfies Saved));
  } catch {
    // Without storage, setup starts at its first step.
  }
}

export function forgetStep(): void {
  try {
    localStorage.removeItem(KEY);
  } catch {
    // Nothing was stored.
  }
}
