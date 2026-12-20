import { type NavItem } from "../../navItem";

/** This feature's rail entries (placed by Rail.tsx). */
export const routinesNav = {
  routines: { key: "routines", label: "Routines", href: "/routines", on: (r) => r.name === "routines" } satisfies NavItem,
};
