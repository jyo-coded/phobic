import { icons, type IconName } from "./icons";

export type { IconName };

/** Icons are fixed strings from our own build (icons.ts), never content from outside. */
export function Icon(p: { name: IconName; small?: boolean; class?: string }) {
  return <svg class={`i ${p.small ? "s" : ""} ${p.class ?? ""}`} viewBox="0 0 24 24" aria-hidden="true" innerHTML={icons[p.name]} />;
}
