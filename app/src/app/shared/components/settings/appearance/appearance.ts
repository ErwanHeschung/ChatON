import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { LucideDynamicIcon, LucideRotateCcw } from '@lucide/angular';
import { ColorPicker } from '@components/color-picker/color-picker';
import { Accent, TextSize, Theme, ThemeService, Token } from '@services/theme.service';

/** Settings › Appearance: built-in themes, their own colors over them live, a wallpaper. */
@Component({
  selector: 'app-appearance',
  imports: [ColorPicker, LucideDynamicIcon],
  templateUrl: './appearance.html',
  styleUrl: './appearance.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class Appearance {
  protected readonly theme = inject(ThemeService);
  protected readonly resetIcon = LucideRotateCcw;
  protected readonly customLabel = $localize`:@@appearance.custom-accent:Your own`;
  /** The token in the picker, and its color when the picker opened. */
  protected readonly wallpaperError = signal(false);
  protected readonly picking = signal<{ token: Token; seed: string } | null>(null);

  protected readonly themes: { id: Theme; label: string }[] = [
    { id: 'system', label: $localize`:@@appearance.system:System` },
    { id: 'nocturne', label: 'Nocturne' },
    { id: 'jour', label: $localize`:@@appearance.jour:Day` },
    { id: 'encre', label: $localize`:@@appearance.encre:Ink` },
  ];
  protected readonly accents: { id: Accent; label: string }[] = [
    { id: 'vert', label: $localize`:@@appearance.green:Green` },
    { id: 'violet', label: $localize`:@@appearance.violet:Violet` },
    { id: 'rose', label: $localize`:@@appearance.pink:Pink` },
    { id: 'orange', label: $localize`:@@appearance.orange:Orange` },
    { id: 'blanc', label: $localize`:@@appearance.neutral:Neutral` },
  ];
  protected readonly sizes: { id: TextSize; label: string }[] = [
    { id: 'small', label: $localize`:@@appearance.small:Small` },
    { id: 'normal', label: $localize`:@@appearance.normal:Normal` },
    { id: 'large', label: $localize`:@@appearance.large:Large` },
  ];
  protected readonly tokens: { id: Token; label: string }[] = [
    { id: 'surface-frame', label: $localize`:@@appearance.t-frame:Around (sidebar, rail)` },
    { id: 'surface-base', label: $localize`:@@appearance.t-base:Conversation` },
    { id: 'surface-panel', label: $localize`:@@appearance.t-panel:Panels` },
    { id: 'surface-raised', label: $localize`:@@appearance.t-raised:Menus and dialogs` },
    { id: 'surface-sunken', label: $localize`:@@appearance.t-sunken:Fields` },
    { id: 'content-primary', label: $localize`:@@appearance.t-text:Text` },
    { id: 'content-secondary', label: $localize`:@@appearance.t-secondary:Secondary text` },
    { id: 'border-subtle', label: $localize`:@@appearance.t-border:Separators` },
  ];

  protected readonly lookName = computed(
    () => this.themes.find((t) => t.id === this.theme.look())?.label ?? '',
  );
  protected readonly customized = computed(() => {
    const mine = this.theme.appearance().colors[this.theme.look()];
    return !!mine && Object.keys(mine).length > 0;
  });

  protected pick(token: Token): void {
    this.picking.set(
      this.picking()?.token === token ? null : { token, seed: this.theme.current(token) },
    );
  }

  /** Scaled down to 1920 px and kept as a JPEG data URL: local storage holds a few MB. */
  protected async pickWallpaper(input: HTMLInputElement): Promise<void> {
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    try {
      const image = await createImageBitmap(file);
      const scale = Math.min(1, 1920 / Math.max(image.width, image.height));
      const canvas = document.createElement('canvas');
      canvas.width = Math.round(image.width * scale);
      canvas.height = Math.round(image.height * scale);
      canvas.getContext('2d')?.drawImage(image, 0, 0, canvas.width, canvas.height);
      this.theme.setWallpaper(canvas.toDataURL('image/jpeg', 0.85));
      this.wallpaperError.set(false);
    } catch {
      this.wallpaperError.set(true);
    }
  }

  protected resetColors(): void {
    this.picking.set(null);
    const colors = { ...this.theme.appearance().colors };
    delete colors[this.theme.look()];
    this.theme.set({ colors });
  }
}
