import { emojiSegments, emojiSize } from './emoji-text.pipe';

describe('emojiSegments', () => {
  it('draws a community emoji only when the community has it', () => {
    const custom = { ronron: 'blob:cat' };
    expect(emojiSegments('salut :ronron: :autre:', custom)).toEqual([
      { text: 'salut ' },
      { text: ':ronron:', src: 'blob:cat' },
      { text: ' :autre:' },
    ]);
    expect(emojiSegments(':toString:', custom)).toEqual([{ text: ':toString:' }]);
  });

  it('shows only emoji large, one community emoji alone as a sticker', () => {
    const custom = { ronron: 'blob:cat' };
    expect(emojiSize(' :ronron: ', custom)).toBe('sticker');
    expect(emojiSize(':ronron: :ronron:', custom)).toBe('jumbo');
    expect(emojiSize('🐱', custom)).toBe('jumbo');
    expect(emojiSize(':ronron: miaou', custom)).toBeNull();
    expect(emojiSize(':autre:', custom)).toBeNull();
    expect(emojiSize('', custom)).toBeNull();
    expect(emojiSize('🐱'.repeat(28), custom)).toBeNull();
  });
});
