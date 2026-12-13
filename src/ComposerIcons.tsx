// Small line icons for the chat input row. They use currentColor, so they follow the theme.
const base = { width: 18, height: 18, viewBox: "0 0 24 24", fill: "none", stroke: "currentColor", strokeWidth: 2, strokeLinecap: "round" as const, strokeLinejoin: "round" as const, "aria-hidden": true };

export const IconMic = () => (<svg {...base}><rect x="9" y="3" width="6" height="11" rx="3" /><path d="M5 11a7 7 0 0 0 14 0M12 18v3" /></svg>);
export const IconVoice = () => (<svg {...base}><path d="M4 10v4M8 7v10M12 4v16M16 7v10M20 10v4" /></svg>);
export const IconCamera = () => (<svg {...base}><path d="M4 8h3l2-3h6l2 3h3v11H4z" /><circle cx="12" cy="13" r="3.5" /></svg>);
export const IconPhoto = () => (<svg {...base}><rect x="3" y="4" width="18" height="16" rx="2" /><circle cx="9" cy="10" r="2" /><path d="m21 16-5-5-9 9" /></svg>);
export const IconSend = () => (<svg {...base}><path d="M12 19V5M6 11l6-6 6 6" /></svg>);
export const IconStop = () => (<svg {...base} fill="currentColor" stroke="none"><rect x="7" y="7" width="10" height="10" rx="2" /></svg>);
export const IconQueue = () => (<svg {...base}><path d="M5 7h14M5 12h14M5 17h8" /></svg>);

const small = { ...base, width: 13, height: 13 };
export const IconLock = () => (<svg {...small} className="loki-chip-icon"><rect x="5" y="11" width="14" height="10" rx="2" /><path d="M8 11V8a4 4 0 0 1 8 0v3" /></svg>);
export const IconCloud = () => (<svg {...small} className="loki-chip-icon"><path d="M7 18h10a4 4 0 0 0 .5-7.97A6 6 0 0 0 6.1 11 3.5 3.5 0 0 0 7 18z" /></svg>);
export const IconAuto = () => (<svg {...small} className="loki-chip-icon"><path d="M12 3l1.8 4.7L18.5 9.5l-4.7 1.8L12 16l-1.8-4.7L5.5 9.5l4.7-1.8z" /><path d="M18 15l.8 2 2 .8-2 .8-.8 2-.8-2-2-.8 2-.8z" /></svg>);
