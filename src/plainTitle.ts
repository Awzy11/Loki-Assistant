/** A title as text: markdown strike-through, bold and code marks removed. */
export const plain = (t: string) => t.replace(/~~|\*\*|`/g, "").trim();
