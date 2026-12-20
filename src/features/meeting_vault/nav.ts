import { type NavItem } from "../../navItem";

/** This feature's rail entries (placed by Rail.tsx). */
export const meetingNav = {
  meeting: { key: "meeting", label: "Meeting", href: "/meeting", on: (r) => r.name === "meeting" } satisfies NavItem,
};
