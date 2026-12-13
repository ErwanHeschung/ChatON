import {
  ChangeDetectionStrategy,
  Component,
  computed,
  ElementRef,
  inject,
  input,
  output,
} from '@angular/core';
import { AsyncPipe } from '@angular/common';
import { DmStore } from '@stores/dm.store';
import { LucideCamera, LucideDynamicIcon } from '@lucide/angular';
import { Avatar, identityHue } from '@components/avatar/avatar';
import { StatusDot } from '@components/users/status-dot/status-dot';
import { PresenceStore } from '@stores/presence.store';
import { Layer, ProfileStyle, splitHandle } from '@models/Dm.model';
import { MediaService } from '@services/media.service';

/**
 * Someone's card: banner, avatar, handle, bio, tinted by their colors and dressed with their images
 * (spec § 3). Editable: the avatar opens the file picker, images can be dragged.
 */
@Component({
  selector: 'app-profile-card',
  imports: [AsyncPipe, Avatar, LucideDynamicIcon, StatusDot],
  templateUrl: './profile-card.html',
  styleUrl: './profile-card.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: {
    '[style.--hue]': 'hue()',
    '[style.--top]': 'profileStyle()?.colors?.[0]',
    '[style.--bottom]': 'profileStyle()?.colors?.[1]',
    '[class.tinted]': 'profileStyle()?.colors?.length === 2',
  },
})
export class ProfileCard {
  /** `@pseudo@instance`. */
  public readonly handle = input.required<string>();
  public readonly pubkey = input.required<string>();
  public readonly picture = input<string | null | undefined>(null);
  public readonly about = input<string | null | undefined>(null);
  public readonly banner = input<string | null | undefined>(null);
  public readonly profileStyle = input<ProfileStyle | null | undefined>(null);
  /** My own card: cat ears. */
  public readonly mine = input(false);
  /** The avatar is a button to change the picture (settings). */
  public readonly editable = input(false);
  public readonly busy = input(false);
  /** The image can be dragged (profile editor). */
  public readonly editLayer = input(false);
  public readonly editPicture = output<void>();
  /** The image dragged to a new center, in card widths. */
  public readonly moveLayer = output<{ x: number; y: number }>();

  // The banner takes the avatar's hue, unless they chose colors or an image.
  protected readonly hue = computed(() => identityHue(this.pubkey()));
  protected readonly cameraIcon = LucideCamera;
  protected readonly parts = computed(() => splitHandle(this.handle()));
  protected readonly nick = computed(() => this.dm.peers()[this.pubkey()]?.display_name ?? null);
  protected readonly layers = computed(() => this.profileStyle()?.layers ?? []);
  private readonly dm = inject(DmStore);
  protected readonly presence = inject(PresenceStore);
  protected readonly media = inject(MediaService);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);

  /** Follows the pointer until it's released; positions stay within the spec's bounds. */
  protected drag(event: PointerEvent, layer: Layer): void {
    if (!this.editLayer()) return;
    event.preventDefault();
    const target = event.target as HTMLElement;
    target.setPointerCapture(event.pointerId);
    const width = this.host.nativeElement.getBoundingClientRect().width;
    const [startX, startY] = [event.clientX, event.clientY];
    const clamp = (v: number, max: number) => Math.min(max, Math.max(0, v));
    const move = (e: PointerEvent) =>
      this.moveLayer.emit({
        x: clamp(layer.x + (e.clientX - startX) / width, 1),
        y: clamp(layer.y + (e.clientY - startY) / width, 2),
      });
    const stop = () => {
      target.removeEventListener('pointermove', move);
      target.removeEventListener('pointerup', stop);
      target.removeEventListener('pointercancel', stop);
    };
    target.addEventListener('pointermove', move);
    target.addEventListener('pointerup', stop);
    target.addEventListener('pointercancel', stop);
  }
}
