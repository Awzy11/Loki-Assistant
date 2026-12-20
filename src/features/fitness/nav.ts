import { brief, type NavItem } from "../../navItem";

/** This feature's rail entries (placed by Rail.tsx). */
export const fitnessNav = {
  fitness: { key: "fitness", label: "Fitness", href: "/fitness", on: (r) => r.name === "fitness" || brief("training")(r) || brief("rhythm")(r) } satisfies NavItem,
};
