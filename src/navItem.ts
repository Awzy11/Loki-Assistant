import type { Route } from "./router";

/** One page in the rail's tab row. Each feature exports its own entries from `features/<name>/nav.ts`;
 *  `Rail.tsx` places them in its spaces, so the order stays defined in one place. */
export type NavItem = { key: string; label: string; href: string; on: (r: Route, today: string) => boolean };
export const brief = (slug: string) => (r: Route) => r.name === "brief" && r.slug === slug;
