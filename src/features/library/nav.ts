import { type NavItem } from "../../navItem";

/** This feature's rail entries (placed by Rail.tsx). */
export const libraryNav = {
  library: { key: "library", label: "Library", href: "/library", on: (r) => r.name === "library" } satisfies NavItem,
};
