import { describe, expect, it } from 'vitest';
import { markdown } from './markdown';

describe('markdown', () => {
  it('styles inline runs, nested', () => {
    expect(markdown('a **b *c* d** ~~d~~ ||e|| `*f*` _g_')[0].runs).toEqual([
      { text: 'a ' },
      { text: 'b ', bold: true },
      { text: 'c', bold: true, italic: true },
      { text: ' d', bold: true },
      { text: ' ' },
      { text: 'd', strike: true },
      { text: ' ' },
      { text: 'e', spoiler: true },
      { text: ' ' },
      { text: '*f*', code: true },
      { text: ' ' },
      { text: 'g', italic: true },
    ]);
  });

  it('links http(s) only, without the trailing punctuation', () => {
    expect(markdown('see https://a.example/x?y=1. javascript:alert(1)')[0].runs).toEqual([
      { text: 'see ' },
      { text: 'https://a.example/x?y=1', href: 'https://a.example/x?y=1' },
      { text: '. javascript:alert(1)' },
    ]);
  });

  it('leaves plain text, handles and arithmetic alone', () => {
    expect(markdown('2 * 3 * 4 @le_a@chat.fr')).toEqual([
      { kind: 'text', runs: [{ text: '2 * 3 * 4 @le_a@chat.fr' }] },
    ]);
  });

  it('cuts code blocks and quotes', () => {
    expect(markdown('hi\n```js\nx **y**\n```\n> quoted\n> more\nafter')).toEqual([
      { kind: 'text', runs: [{ text: 'hi' }] },
      { kind: 'code', runs: [{ text: 'x **y**', code: true }] },
      { kind: 'quote', runs: [{ text: 'quoted\nmore' }] },
      { kind: 'text', runs: [{ text: 'after' }] },
    ]);
  });
});
