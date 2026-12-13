import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  input,
  linkedSignal,
  output,
  signal,
} from '@angular/core';
import { invoke } from '@tauri-apps/api/core';
import { ColorPicker } from '@components/color-picker/color-picker';
import { ProfileCard } from '@components/users/profile-card/profile-card';
import { CmdError } from '@models/Auth.model';
import { Layer, ProfileStyle } from '@models/Dm.model';
import { MediaService } from '@services/media.service';
import { DmStore } from '@stores/dm.store';

interface Draft {
  about: string;
  banner: string | null;
  style: ProfileStyle;
}

/** Pairs to start from; the two pickers go anywhere else. */
const PRESETS: [string, string][] = [
  ['#7c3aed', '#db2777'],
  ['#0ea5e9', '#6366f1'],
  ['#14b8a6', '#22c55e'],
  ['#f97316', '#e11d48'],
  ['#eab308', '#f97316'],
  ['#1e293b', '#0f172a'],
  ['#f9a8d4', '#c4b5fd'],
  ['#64748b', '#cbd5e1'],
];
export const MAX_ABOUT = 190;

/**
 * My card as others see it, edited live: bio, banner, colors and an image laid on it (spec § 3).
 * Changes are kept as a draft until saved, like Discord; the images upload as they're picked.
 * The display name and picture rows are projected in.
 */
@Component({
  selector: 'app-profile-editor',
  imports: [ColorPicker, ProfileCard],
  templateUrl: './profile-editor.html',
  styleUrl: './profile-editor.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ProfileEditor {
  public readonly handle = input.required<string>();
  public readonly pubkey = input.required<string>();
  public readonly picture = input<string | null | undefined>(null);
  /** The picture is uploading. */
  public readonly busy = input(false);
  public readonly editPicture = output<void>();

  protected readonly media = inject(MediaService);
  private readonly dm = inject(DmStore);
  protected readonly presets = PRESETS;
  protected readonly maxAbout = MAX_ABOUT;
  protected readonly slots = [
    { i: 0 as const, label: $localize`:@@profile.color-top:Top` },
    { i: 1 as const, label: $localize`:@@profile.color-bottom:Bottom` },
  ];
  /** The color open in the picker. */
  protected readonly picking = signal<0 | 1 | null>(null);

  private readonly saved = computed<Draft>(() => {
    const me = this.dm.peers()[this.pubkey()];
    return {
      about: me?.about ?? '',
      banner: me?.banner ?? null,
      style: me?.style ?? { colors: [], layers: [] },
    };
  });
  /** What the card shows: saved, plus what I changed. Reset when the saved profile changes. */
  protected readonly draft = linkedSignal(() => this.saved());
  protected readonly dirty = computed(
    () => JSON.stringify(this.draft()) !== JSON.stringify(this.saved()),
  );
  protected readonly state = signal<'idle' | 'uploading' | 'saving' | 'done' | CmdError['code']>(
    'idle',
  );

  protected setAbout(about: string): void {
    this.draft.update((d) => ({ ...d, about }));
  }

  /** `slot` 0 is the top color, 1 the bottom; the other one follows on first pick. */
  protected setColor(slot: 0 | 1, color: string): void {
    if (!/^#[0-9a-f]{6}$/i.test(color)) return;
    this.draft.update((d) => {
      const colors = d.style.colors.length === 2 ? [...d.style.colors] : [color, color];
      colors[slot] = color.toLowerCase();
      return { ...d, style: { ...d.style, colors } };
    });
  }

  protected setColors(colors: [string, string]): void {
    this.draft.update((d) => ({ ...d, style: { ...d.style, colors: [...colors] } }));
  }

  protected clearColors(): void {
    this.picking.set(null);
    this.draft.update((d) => ({ ...d, style: { ...d.style, colors: [] } }));
  }

  protected async setBanner(input: HTMLInputElement): Promise<void> {
    const url = await this.upload(input);
    if (url) this.draft.update((d) => ({ ...d, banner: url }));
  }

  protected clearBanner(): void {
    this.draft.update((d) => ({ ...d, banner: null }));
  }

  /** One image on the card (spec § 3): a new one replaces it. */
  protected async addLayer(input: HTMLInputElement): Promise<void> {
    const url = await this.upload(input);
    if (url) this.setLayers([{ url, x: 0.8, y: 0.3, w: 0.35, r: 0, o: 1 }]);
  }

  protected updateLayer(change: Partial<Layer>): void {
    this.setLayers(this.draft().style.layers.map((l) => ({ ...l, ...change })));
  }

  protected removeLayer(): void {
    this.setLayers([]);
  }

  protected reset(): void {
    this.draft.set(this.saved());
    this.state.set('idle');
  }

  protected save(): void {
    const { about, banner, style } = this.draft();
    this.state.set('saving');
    invoke('set_profile', { about, banner, style })
      .then(async () => {
        await this.dm.resolve(this.pubkey(), true);
        this.state.set('done');
      })
      .catch((e: CmdError) => this.state.set(e.code ?? 'internal'));
  }

  private setLayers(layers: Layer[]): void {
    this.draft.update((d) => ({ ...d, style: { ...d.style, layers } }));
  }

  /** Public, on my instance: its URL, or null (error shown). */
  private async upload(input: HTMLInputElement): Promise<string | null> {
    const file = input.files?.[0];
    input.value = '';
    if (!file) return null;
    this.state.set('uploading');
    try {
      const url = await this.media.upload<string>('upload_profile_image', file);
      this.state.set('idle');
      return url;
    } catch (e) {
      this.state.set((e as CmdError).code ?? 'internal');
      return null;
    }
  }
}
