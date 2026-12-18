// Per-machine UI preferences in the WebView's localStorage (theme, panel sizes, recents).
// Keys are prefixed `underleaf:`; values saved by older versions under `localleaf:` or `texcraft:` are
// still read, and rewritten under the new prefix on the next save.

const PREFIX = "underleaf:";
const OLD_PREFIXES = ["localleaf:", "texcraft:"];

export function readStored(key: string): string | null {
  try {
    for (const prefix of [PREFIX, ...OLD_PREFIXES]) {
      const value = localStorage.getItem(prefix + key);
      if (value !== null) return value;
    }
    return null;
  } catch {
    return null;
  }
}

export function writeStored(key: string, value: string) {
  try {
    localStorage.setItem(PREFIX + key, value);
    for (const prefix of OLD_PREFIXES) localStorage.removeItem(prefix + key);
  } catch {
    /* storage unavailable: the preference just isn't remembered */
  }
}

export function removeStored(key: string) {
  try {
    localStorage.removeItem(PREFIX + key);
    for (const prefix of OLD_PREFIXES) localStorage.removeItem(prefix + key);
  } catch {
    /* ignore */
  }
}
