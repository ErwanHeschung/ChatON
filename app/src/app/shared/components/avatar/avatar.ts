import { ChangeDetectionStrategy, Component, computed, inject, input } from '@angular/core';
import { AsyncPipe } from '@angular/common';
import { MediaService } from '@services/media.service';

/**
 * A person or a community: its picture (fetched through core) or, without one, its initial on a
 * color derived from `seed`, so the same key always gets the same color.
 */
@Component({
  selector: 'app-avatar',
  imports: [AsyncPipe],
  templateUrl: './avatar.html',
  styleUrl: './avatar.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: {
    '[class]': 'size() + " " + shape()',
    '[class.ears]': 'ears()',
    '[style.--avatar-hue]': 'hue()',
  },
})
export class Avatar {
  protected readonly media = inject(MediaService);
  /** Remote picture URL; null shows the initial. */
  public readonly picture = input<string | null | undefined>(null);
  public readonly name = input.required<string>();
  /** A stable id (pubkey, community id); defaults to the name. */
  public readonly seed = input('');
  public readonly size = input<'xs' | 'sm' | 'md' | 'lg' | 'xl' | '2xl'>('md');
  public readonly shape = input<'circle' | 'square'>('circle');
  /** Cat ears: marks me. */
  public readonly ears = input(false);

  /** First letter or digit: "@lea@chaton.fr" gives "L". */
  protected readonly initial = computed(
    () =>
      this.name()
        .match(/[\p{L}\p{N}]/u)?.[0]
        ?.toUpperCase() ?? '?',
  );

  protected readonly hue = computed(() => identityHue(this.seed() || this.name()));
}

/** A key's own hue (0-360), the same everywhere: avatar, name in messages. */
export function identityHue(seed: string): number {
  let hash = 2166136261; // FNV-1a: close seeds (k1, k2) land far apart
  for (const char of seed) {
    hash = Math.imul(hash ^ char.charCodeAt(0), 16777619);
  }
  const hue = (hash >>> 0) % 270;
  // Greens (75-165) are skipped: green says me, what's selected and the main action.
  return hue < 75 ? hue : hue + 90;
}
