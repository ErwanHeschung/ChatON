import { ChangeDetectionStrategy, Component, computed, linkedSignal, model } from '@angular/core';

interface Hsv {
  h: number;
  s: number;
  v: number;
}

const HEX = /^#[0-9a-f]{6}$/i;

/**
 * Our own color picker, not the system's: a saturation × brightness square, a hue slider and
 * the hex code. `value` (#rrggbb) changes live while dragging.
 */
@Component({
  selector: 'app-color-picker',
  templateUrl: './color-picker.html',
  styleUrl: './color-picker.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ColorPicker {
  public readonly value = model('#000000');

  // Kept as HSV: going through hex would lose the hue of a gray.
  protected readonly hsv = linkedSignal<string, Hsv>({
    source: this.value,
    computation: (hex, prev) =>
      prev && toHex(prev.value) === hex.toLowerCase() ? prev.value : toHsv(hex),
  });
  protected readonly round = Math.round;
  protected readonly pure = computed(() => toHex({ h: this.hsv().h, s: 1, v: 1 }));

  protected set(change: Partial<Hsv>): void {
    const hsv = { ...this.hsv(), ...change };
    this.hsv.set(hsv);
    this.value.set(toHex(hsv));
  }

  protected typed(text: string): void {
    const hex = text.startsWith('#') ? text : `#${text}`;
    if (HEX.test(hex)) this.value.set(hex.toLowerCase());
  }

  protected drag(event: PointerEvent): void {
    const area = event.currentTarget as HTMLElement;
    area.setPointerCapture(event.pointerId);
    const at = (e: PointerEvent) => {
      const box = area.getBoundingClientRect();
      const clamp = (n: number) => Math.min(1, Math.max(0, n));
      this.set({
        s: clamp((e.clientX - box.left) / box.width),
        v: 1 - clamp((e.clientY - box.top) / box.height),
      });
    };
    at(event);
    const stop = () => {
      area.removeEventListener('pointermove', at);
      area.removeEventListener('pointerup', stop);
      area.removeEventListener('pointercancel', stop);
    };
    area.addEventListener('pointermove', at);
    area.addEventListener('pointerup', stop);
    area.addEventListener('pointercancel', stop);
  }

  /** Arrows move in the square, by 5 % (Shift: 1 %). */
  protected key(event: KeyboardEvent): void {
    const step = event.shiftKey ? 0.01 : 0.05;
    const move: Record<string, Partial<Hsv>> = {
      ArrowLeft: { s: -step },
      ArrowRight: { s: step },
      ArrowUp: { v: step },
      ArrowDown: { v: -step },
    };
    const d = move[event.key];
    if (!d) return;
    event.preventDefault();
    const { s, v } = this.hsv();
    const clamp = (n: number) => Math.min(1, Math.max(0, n));
    this.set({ s: clamp(s + (d.s ?? 0)), v: clamp(v + (d.v ?? 0)) });
  }
}

export function toHsv(hex: string): Hsv {
  if (!HEX.test(hex)) return { h: 0, s: 0, v: 0 };
  const [r, g, b] = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255);
  const max = Math.max(r, g, b);
  const d = max - Math.min(r, g, b);
  let h = 0;
  if (d) {
    if (max === r) h = ((g - b) / d) % 6;
    else if (max === g) h = (b - r) / d + 2;
    else h = (r - g) / d + 4;
  }
  return { h: (h * 60 + 360) % 360, s: max ? d / max : 0, v: max };
}

export function toHex({ h, s, v }: Hsv): string {
  const f = (n: number) => {
    const k = (n + h / 60) % 6;
    return v - v * s * Math.max(0, Math.min(k, 4 - k, 1));
  };
  return (
    '#' +
    [f(5), f(3), f(1)]
      .map((c) =>
        Math.round(c * 255)
          .toString(16)
          .padStart(2, '0'),
      )
      .join('')
  );
}
