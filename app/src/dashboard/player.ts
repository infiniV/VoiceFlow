import { useCallback, useEffect, useRef, useState } from "react";
import { commands } from "@/lib/bindings";
import { errorMessage, fileSrc } from "@/lib/platform";

export type Playing = { id: number; ms: number };

/** Plays one recording at a time, a take unless `find` knows other files. `onGone` is told when there is nothing to play. */
export function usePlayer(onGone: (says: string) => void, find: (id: number) => Promise<string | null> = commands.historyAudio) {
  const [playing, setPlaying] = useState<Playing | null>(null);
  const audio = useRef<HTMLAudioElement>(null);
  const asked = useRef(0);

  const stop = useCallback(() => {
    asked.current++;
    audio.current?.pause();
    setPlaying(null);
  }, []);
  useEffect(() => stop, [stop]);

  const play = async (id: number, from = 0) => {
    stop();
    const ask = asked.current;
    try {
      const path = await find(id);
      if (ask !== asked.current) return;
      if (!path) return onGone("The recording is gone.");
      const el = (audio.current ??= new Audio());
      el.ontimeupdate = () => ask === asked.current && setPlaying({ id, ms: el.currentTime * 1000 });
      el.onended = stop;
      el.src = fileSrc(path);
      // Before the file is read this is where it will start.
      el.currentTime = from / 1000;
      setPlaying({ id, ms: from });
      await el.play();
    } catch (e) {
      // Stopping, or playing another one, ends the wait for this one with an error.
      if (ask !== asked.current) return;
      stop();
      onGone(`The recording can't be played: ${errorMessage(e)}`);
    }
  };
  /** Moves within what is playing. */
  const seek = (ms: number) => {
    if (!playing || !audio.current) return;
    audio.current.currentTime = ms / 1000;
    setPlaying({ ...playing, ms });
  };
  return { playing, play, stop, seek };
}
