import { cubicOut } from "svelte/easing";
import { prefersReducedMotion } from "svelte/motion";

const time = (ms: number) => (prefersReducedMotion.current ? 0 : ms);

/** Transition settings that respect the system's wish for less motion. */
export const rise = (y = 14, delay = 0) => ({ y: prefersReducedMotion.current ? 0 : y, duration: time(260), delay: time(delay), easing: cubicOut });
export const grow = () => ({ start: 0.85, duration: time(200), easing: cubicOut });
export const quick = () => ({ duration: time(160), easing: cubicOut });
export const move = () => ({ duration: time(260), easing: cubicOut });
