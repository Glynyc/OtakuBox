// DLsite product codes (pure, tested). src-tauri/src/codes.rs follows the same rules.

/** RJ/VJ/BJ/RE followed by 6 to 8 digits, not inside a longer run of letters or digits. */
const CODE_RE = /(?<![A-Za-z0-9])(RJ|VJ|BJ|RE)(\d{6,8})(?![0-9])/gi;

/** Every product code in `text` (a folder name, a pasted list), upper-cased, in order, without repeats. */
export function findCodes(text: string): string[] {
  const out: string[] = [];
  for (const m of text.matchAll(CODE_RE)) {
    const code = (m[1] + m[2]).toUpperCase();
    if (!out.includes(code)) out.push(code);
  }
  return out;
}

export function isCode(text: string): boolean {
  return /^(RJ|VJ|BJ|RE)\d{6,8}$/.test(text);
}

/** The work in DLsite Play, for the system browser. */
export function playUrl(code: string): string {
  return isCode(code) ? `https://play.dlsite.com/work/${code}/tree` : "https://play.dlsite.com/";
}

/**
 * The work's page on DLsite. Any store section redirects to the right one for the code,
 * so one fixed section is enough.
 */
export function dlsiteUrl(code: string): string | null {
  if (!isCode(code)) return null;
  return `https://www.dlsite.com/home/work/=/product_id/${code}.html`;
}
