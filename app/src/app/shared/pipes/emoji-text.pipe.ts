import { Pipe, PipeTransform } from '@angular/core';
import { parse } from '@twemoji/parser';

/** A run of text, or one emoji with its Twemoji image (`text` stays the emoji, for `alt`). */
export interface Segment {
  text: string;
  src?: string;
}

/** The one Twemoji file named without the FE0Fs the parser keeps (👁️‍🗨️): checked over every emoji. */
const RENAMED: Record<string, string> = { '1f441-fe0f-200d-1f5e8-fe0f': '1f441-200d-1f5e8' };

/** Twemoji's SVGs, fetched at build time into public/twemoji (scripts/twemoji.mjs). */
export const twemojiUrl = (codepoints: string) =>
  `twemoji/${RENAMED[codepoints] ?? codepoints}.svg`;

/**
 * Splits text into plain runs and emoji: `:name:` of the community's own (`custom`, name → image),
 * Twemoji for the others, so every OS draws the same emoji.
 */
export function emojiSegments(text: string, custom: Record<string, string> = {}): Segment[] {
  const segments: Segment[] = [];
  let at = 0;
  for (const m of text.matchAll(/:([A-Za-z0-9_]{2,32}):/g)) {
    const src = Object.hasOwn(custom, m[1]) ? custom[m[1]] : undefined;
    if (src) {
      segments.push(...twemoji(text.slice(at, m.index)), { text: m[0], src });
      at = m.index + m[0].length;
    }
  }
  segments.push(...twemoji(text.slice(at)));
  return segments;
}

/**
 * Only emoji: `jumbo`, shown large. One community emoji alone: `sticker`, larger still
 * (spec § 9, Emojis de la communauté).
 */
export function emojiSize(
  text: string,
  custom: Record<string, string> = {},
): 'sticker' | 'jumbo' | null {
  const parts = emojiSegments(text, custom).filter((p) => p.text.trim());
  if (!parts.length || parts.length > 27 || parts.some((p) => !p.src)) return null;
  return parts.length === 1 && Object.hasOwn(custom, parts[0].text.slice(1, -1))
    ? 'sticker'
    : 'jumbo';
}

function twemoji(text: string): Segment[] {
  const segments: Segment[] = [];
  let at = 0;
  for (const e of parse(text, { buildUrl: twemojiUrl })) {
    const [start, end] = e.indices;
    if (start > at) {
      segments.push({ text: text.slice(at, start) });
    }
    segments.push({ text: e.text, src: e.url });
    at = end;
  }
  if (at < text.length) {
    segments.push({ text: text.slice(at) });
  }
  return segments;
}

@Pipe({ name: 'emojiText' })
export class EmojiTextPipe implements PipeTransform {
  transform(text: string, custom?: Record<string, string>): Segment[] {
    return emojiSegments(text, custom);
  }
}
