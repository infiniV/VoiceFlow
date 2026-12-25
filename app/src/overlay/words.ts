/** How long words stay after the last new one. */
export const STAY_MS = 4_000;
/** Enough letters to reach into the light from the far end. What is further back is dropped. */
const KEEP = 90;
/** How quickly the line makes room again after new words, per second. */
const PULL = 7;
/** Seconds a new word takes to come up. */
const RISE = 0.14;

export type LiveWords = {
  element: HTMLElement;
  /** More of what the user said, with the spaces between the words. */
  add: (text: string) => void;
  /** Moves the line on by `dt` seconds. */
  step: (dt: number) => void;
  /** They have been there for long enough: `leave` fades them, `clear` forgets them. */
  leave: () => void;
  clear: () => void;
};

/**
 * The last few words of the take. New ones come up whole behind the others, in the room at the end of the line, and the
 * line then moves back into the light, where the CSS lets the oldest fade. With `still` nothing moves: words fill the
 * line one after another, and a full line starts again.
 */
export function createWords(still: boolean): LiveWords {
  const older = document.createTextNode("");
  const newest = document.createElement("span");
  const run = document.createElement("span");
  run.append(older, newest);
  const element = document.createElement("span");
  element.className = "said";
  element.dataset.still = String(still);
  // Read aloud by a screen reader, they would go straight back into the microphone.
  element.setAttribute("aria-hidden", "true");
  element.append(run);

  // How far the line still has to go, and how fast it goes, in pixels. `age` is that of the newest words.
  let left = 0;
  let speed = 0;
  let back = 1;
  let age = RISE;
  const place = () => {
    run.style.transform = left ? `translateX(${(left * back).toFixed(1)}px)` : "";
    newest.style.opacity = age < RISE ? (age / RISE).toFixed(2) : "";
  };
  const clear = () => {
    older.data = newest.textContent = "";
    left = speed = 0;
    age = RISE;
    place();
  };

  return {
    element,
    clear,
    leave: () => void (element.dataset.leaving = "true"),
    add(text) {
      if (element.dataset.leaving === "true") clear();
      element.dataset.leaving = "false";
      older.data = (older.data + newest.textContent).slice(-KEEP);
      newest.textContent = "";
      if (!older.data) text = text.trimStart();
      if (!text) return;
      const before = run.offsetWidth;
      newest.textContent = text;
      const room = element.clientWidth;
      if (still) {
        if (older.data && run.offsetWidth > room) {
          older.data = "";
          newest.textContent = text.trimStart();
        }
        element.dataset.long = String(run.offsetWidth > room);
        return;
      }
      back = getComputedStyle(run).direction === "rtl" ? -1 : 1;
      left = Math.min(left + run.offsetWidth - before, room);
      age = 0;
      place();
    },
    step(dt) {
      if (!left && age >= RISE) return;
      age += dt;
      // A spring that never swings past its end, so a word that comes while the line moves doesn't jerk it.
      const push = (speed + PULL * left) * dt;
      const rest = Math.exp(-PULL * dt);
      left = (left + push) * rest;
      speed = (speed - PULL * push) * rest;
      if (left < 0.3) left = speed = 0;
      place();
    },
  };
}
