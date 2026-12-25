import { useEffect, useRef } from "react";
import { mountAurora } from "@/lib/aurora";
import type { Scene } from "@/lib/aurora";
import { useSettings } from "@/dashboard/settings";

/** A scene of the aurora. `className` places it: "light under-header", "light fill", or none inside `.sky`. */
export function Light({ scene, className }: { scene: Scene; className?: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const { theme } = useSettings();
  useEffect(() => mountAurora(canvas.current!, scene, theme), [scene, theme]);
  return <canvas ref={canvas} aria-hidden="true" className={className} />;
}
