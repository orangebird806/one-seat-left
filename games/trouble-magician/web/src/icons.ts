const paths: Record<string, string> = {
  dragon:
    '<path d="M14 39 Q5 23 17 13 L18 24 31 10 30 22 44 17 37 28 Q48 38 37 47 L26 43 16 49 20 36Z"/><path d="m31 29 3-1M20 34l10 3"/>',
  ghost:
    '<path d="M15 43V27a15 15 0 0 1 30 0v20l-7-5-8 6-7-6-8 5Z"/><path d="M25 28v4m11-4v4m-10 7q5 4 9-1"/>',
  moon: '<path d="M39 12a20 20 0 1 0 9 30A20 20 0 0 1 39 12Z"/><path d="m43 12 2 6 6 2-6 2-2 6-2-6-6-2 6-2Z"/>',
  owl: '<path d="m15 14 13 6 16-6-1 16q5 20-14 22Q10 49 15 30Z"/><circle cx="23" cy="30" r="7"/><circle cx="37" cy="30" r="7"/><path d="m27 39 3 4 3-4m-11 8 2 4m12-4-2 4"/>',
  bolt: '<path d="m34 7-19 27h13l-4 20 23-30H33Z"/>',
  snow: '<path d="M30 9v42M12 19l36 22M12 41l36-22M24 13l6 5 6-5M24 47l6-5 6 5M13 25l8-1-1-8M47 35l-8 1 1 8M13 35l8 1-1 8M47 25l-8-1 1-8"/>',
  fire: '<path d="M30 7c4 19 17 17 17 31a17 17 0 0 1-34 0c0-10 8-15 9-23 4 6 2 13 4 15 8-8 5-16 4-23Z"/><path d="M31 33c0 6-9 8-7 14s14 6 14-2c0-4-4-6-7-12Z"/>',
  potion:
    '<path d="M24 10h12v7h-2v11l10 14q6 11-7 11H23q-13 0-7-11l10-14V17h-2Z"/><path d="M19 38q10-5 22 0M26 17h8m-11 29 1-2m10 3 1-2"/>',
};
export function icon(name: string, cls = "") {
  return `<svg class="icon ${cls}" viewBox="0 0 60 60" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${paths[name] || paths.moon}</svg>`;
}
