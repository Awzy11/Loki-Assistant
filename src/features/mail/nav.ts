import { type NavItem } from "../../navItem";

/** This feature's rail entries (placed by Rail.tsx). */
export const mailNav = {
  mail: { key: "mail", label: "Mail", href: "/mail", on: (r) => r.name === "maildash" || r.name === "mailreview" } satisfies NavItem,
};
