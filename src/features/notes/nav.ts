import { brief, type NavItem } from "../../navItem";

/** This feature's rail entries (placed by Rail.tsx). */
export const notesNav = {
  backlog: { key: "backlog", label: "Backlog", href: "/b/backlog", on: brief("backlog") } satisfies NavItem,
};
