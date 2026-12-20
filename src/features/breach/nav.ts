import { type NavItem } from "../../navItem";

/** This feature's rail entries (placed by Rail.tsx). */
export const breachNav = {
  breach: { key: "breach", label: "Breach Watch", href: "/breach", on: (r) => r.name === "breach" } satisfies NavItem,
};
