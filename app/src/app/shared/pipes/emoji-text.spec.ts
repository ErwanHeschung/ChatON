import { emojiSegments } from './emoji-text.pipe';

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
});
