import type { DeviceInfo, DeviceKey, Settings_Serialize } from "@/lib/bindings";
import { Select } from "@/dashboard/components/ui";

/** The chosen microphone is not connected. */
export const micIsGone = (s: Settings_Serialize, devices: DeviceInfo[] | undefined) => !!s.audio.input && !!devices && !devices.some((d) => d.key === s.audio.input);

/** The microphone the app listens to. */
export const micInUse = (s: Settings_Serialize, devices: DeviceInfo[]) =>
  s.audio.input ? devices.find((d) => d.key === s.audio.input) : (devices.find((d) => d.is_default) ?? devices[0]);

export function Microphone({ settings: s, devices, onPick }: { settings: Settings_Serialize; devices: DeviceInfo[] | undefined; onPick: (key: DeviceKey | null) => void }) {
  const usual = devices?.find((d) => d.is_default);
  return (
    <Select aria-label="Microphone" value={s.audio.input ?? ""} onChange={(e) => onPick(e.target.value || null)}>
      <option value="">Same as the system{usual && ` (${usual.name})`}</option>
      {micIsGone(s, devices) && <option value={s.audio.input!}>Not connected</option>}
      {devices?.map((d) => (
        <option key={d.key} value={d.key}>
          {d.name}
        </option>
      ))}
    </Select>
  );
}
