import { useEffect, useRef, useState } from "react";
import { commands, events } from "@/lib/bindings";
import { createLoop, createMeter, createRibbon, createVoice, reducedMotion } from "@/lib/aurora";
import type { Look } from "@/lib/aurora";
import { levelToAmp } from "@/lib/format";
import { errorMessage } from "@/lib/platform";
import { useToast } from "@/dashboard/components/ui";
import { useEvent } from "@/dashboard/hooks";
import { useSettings } from "@/dashboard/settings";

const LOOK: Look = { slope: 0.02, cy: 0.62, thin: 0.16, wide: 0.5, wave: 0.12, bend: 0.45, seed: 3.2, lit: 1, crest: 0.75, fade: [0.15, 0.15], calm: 0 };
const HEIGHT = 56;
const SCALE = 0.6;
const RATE = 20;
/** The same loudness that passes the microphone step of setup. */
const HEARD = 0.25;
const LOST_MS = 400;

/** Listens while it is on the page: a strip of the user's own light, and in words whether anything was heard. */
export function MicTest({ onFail }: { onFail: () => void }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const heard = useRef<(rms: number) => void>(() => {});
  const [hears, setHears] = useState(false);
  const { theme } = useSettings();
  const toast = useToast();
  const failed = useRef(onFail);
  useEffect(() => {
    failed.current = onFail;
  });

  useEffect(() => {
    commands.micTest(true).catch((e) => {
      toast.push(`The microphone couldn't be opened: ${errorMessage(e)}`, { tone: "error" });
      failed.current();
    });
    return () => void commands.micTest(false).catch(() => {});
  }, [toast]);

  useEffect(() => {
    const el = canvas.current!;
    const still = reducedMotion();
    const ribbon = createRibbon(LOOK, theme, el.clientWidth, HEIGHT, SCALE);
    const voice = createVoice(ribbon.width, SCALE, 60, 0.06, still ? 0.6 : 0);
    const hear = createMeter();
    let level = 0;
    let at = 0;
    el.width = ribbon.width;
    el.height = ribbon.height;
    const paint = () => {
      const { width, height, data } = ribbon.paint(voice.t, voice.loudness());
      el.getContext("2d")?.putImageData(new ImageData(data, width, height), 0, 0);
    };
    const loop = createLoop(RATE, (dt) => {
      if (performance.now() - at > LOST_MS) level = 0;
      voice.step(dt, level);
      paint();
      return level > 0 || !voice.settled(0);
    });
    if (el.getContext("2d")) paint();
    heard.current = (rms) => {
      if (still) return;
      level = hear(rms);
      at = performance.now();
      loop.start();
    };
    return () => {
      heard.current = () => {};
      loop.stop();
    };
  }, [theme]);

  useEvent(events.levelEvent, ({ rms }) => {
    heard.current(rms ?? 0);
    if (levelToAmp(rms) >= HEARD) setHears(true);
  });

  return (
    <>
      <canvas ref={canvas} aria-hidden="true" className="strip" />
      <p role="status" className="small soft">
        {hears ? "It hears you." : "Say something…"}
      </p>
    </>
  );
}
