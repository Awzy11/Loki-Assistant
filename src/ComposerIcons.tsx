// Small line icons for the chat input row. They use currentColor, so they follow the theme.
const base = { width: 18, height: 18, viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", strokeWidth: 2, strokeLinecap: "round" as const, strokeLinejoin: "round" as const, "aria-hidden": true };

export const IconMic = () => (<svg {...base}><rect x="9" y="3" width="6" height="11" rx="3" /><path d="M5 11a7 7 0 0 0 14 0M12 18v3" /></svg>);
export const IconVoice = () => (<svg {...base}><path d="M4 10v4M8 7v10M12 4v16M16 7v10M20 10v4" /></svg>);
export const IconCamera = () => (<svg {...base}><path d="M4 8h3l2-3h6l2 3h3v11H4z" /><circle cx="12" cy="13" r="3.5" /></svg>);
export const IconSend = () => (<svg {...base}><path d="M12 19V5M6 11l6-6 6 6" /></svg>);
export const IconStop = () => (<svg {...base} fill="currentColor" stroke="none"><rect x="7" y="7" width="10" height="10" rx="2" /></svg>);
export const IconQueue = () => (<svg {...base}><path d="M5 7h14M5 12h14M5 17h8" /></svg>);
