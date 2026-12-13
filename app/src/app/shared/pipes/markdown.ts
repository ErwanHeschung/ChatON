/**
 * The Markdown a message may use (Discord's subset): ```code blocks```, `> quotes`,
 * `code`, **bold**, *italic* or _italic_, ~~strike~~, ||spoiler|| and http(s) links.
 * It yields styled runs, never HTML: the template draws them, nothing is injected.
 */
export interface Run {
  text: string;
  bold?: true;
  italic?: true;
  strike?: true;
  spoiler?: true;
  code?: true;
  /** A link: http(s) only, opened by core in the system browser. */
  href?: string;
}

export interface Block {
  kind: 'text' | 'quote' | 'code';
  runs: Run[];
}

type Style = Omit<Run, 'text'>;

const FENCE = /```(?:[^\n`]*\n)?([\s\S]*?)```/g;
const INLINE =
  /`([^`\n]+)`|\*\*(.+?)\*\*|~~(.+?)~~|\|\|(.+?)\|\||\*(?!\s)(.+?)\*|(?<!\w)_(?!\s)(.+?)_(?!\w)|(https?:\/\/[^\s<>]*[^\s<>.,:;"'!?)\]])/gs;

function inline(text: string, style: Style = {}): Run[] {
  const runs: Run[] = [];
  let at = 0;
  for (const m of text.matchAll(INLINE)) {
    if (m.index > at) runs.push({ ...style, text: text.slice(at, m.index) });
    const [all, code, bold, strike, spoiler, star, under, url] = m;
    if (code !== undefined) runs.push({ ...style, text: code, code: true });
    else if (bold !== undefined) runs.push(...inline(bold, { ...style, bold: true }));
    else if (strike !== undefined) runs.push(...inline(strike, { ...style, strike: true }));
    else if (spoiler !== undefined) runs.push(...inline(spoiler, { ...style, spoiler: true }));
    else if (star !== undefined || under !== undefined)
      runs.push(...inline(star ?? under, { ...style, italic: true }));
    else runs.push({ ...style, text: url, href: url });
    at = m.index + all.length;
  }
  if (at < text.length) runs.push({ ...style, text: text.slice(at) });
  return runs;
}

/** Lines starting with `>` make a quote; the others stay text, newlines kept. */
function lines(text: string, blocks: Block[]): void {
  let kind: 'text' | 'quote' | null = null;
  let held: string[] = [];
  const flush = () => {
    if (kind && held.length) blocks.push({ kind, runs: inline(held.join('\n')) });
    held = [];
  };
  for (const line of text.split('\n')) {
    const quoted = /^> ?/.exec(line);
    const next = quoted ? 'quote' : 'text';
    if (next !== kind) flush();
    kind = next;
    held.push(quoted ? line.slice(quoted[0].length) : line);
  }
  flush();
}

export function markdown(text: string): Block[] {
  const blocks: Block[] = [];
  let at = 0;
  for (const m of text.matchAll(FENCE)) {
    // The newlines around a block are the block's, not text.
    const before = text.slice(at, m.index).replace(/\n$/, '');
    if (before) lines(before, blocks);
    blocks.push({ kind: 'code', runs: [{ text: m[1].replace(/\n$/, ''), code: true }] });
    at = m.index + m[0].length;
    if (text[at] === '\n') at++;
  }
  if (at < text.length || !blocks.length) lines(text.slice(at), blocks);
  return blocks;
}
