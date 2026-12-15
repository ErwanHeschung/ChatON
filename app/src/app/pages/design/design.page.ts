import { CdkMenu, CdkMenuItem, CdkMenuTrigger } from '@angular/cdk/menu';
import { ChangeDetectionStrategy, Component, inject, signal } from '@angular/core';
import { Sound, SoundService } from '@services/sound.service';
import { Avatar } from '@components/avatar/avatar';
import { AudioPlayer, toWav } from '@components/chats/audio-player/audio-player';
import { ColorPicker } from '@components/color-picker/color-picker';
import { DateTime, nextHour } from '@components/date-time/date-time';
import { Select, SelectOption } from '@components/select/select';
import { LucideDynamicIcon, LucidePlus, LucideSettings, LucideTrash2 } from '@lucide/angular';

/** Every component of the design system on one page (development builds only: `/design`). */
@Component({
  selector: 'app-design-page',
  imports: [
    ColorPicker,
    AudioPlayer,
    Avatar,
    CdkMenu,
    CdkMenuItem,
    CdkMenuTrigger,
    DateTime,
    LucideDynamicIcon,
    Select,
    SelectOption,
  ],
  templateUrl: './design.page.html',
  styleUrl: './design.page.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class DesignPage {
  protected readonly icons = { plus: LucidePlus, settings: LucideSettings, trash: LucideTrash2 };
  protected readonly length = signal('86400');
  protected readonly when = signal(nextHour());
  protected readonly color = signal('#7c3aed');
  protected readonly level = signal(40);
  /** 7 s of a quiet 440 Hz tone, to try the audio player. */
  protected readonly tone = URL.createObjectURL(wav(7));
  protected readonly sound = inject(SoundService);
  protected readonly sounds: Sound[] = [
    'message',
    'mention',
    'ring',
    'ringback',
    'join',
    'leave',
    'peer-join',
    'peer-leave',
    'mute',
    'unmute',
    'deafen',
    'undeafen',
    'share-start',
    'share-stop',
  ];
  protected readonly names = ['Léa', 'Sam', 'Noa', 'Atelier Rust', 'Collectif Vélo', 'Erwan'];
}

/** A 440 Hz tone, as a WAV. */
function wav(seconds: number): Blob {
  const rate = 8000;
  const buffer = new AudioBuffer({ length: rate * seconds, sampleRate: rate });
  buffer
    .getChannelData(0)
    .forEach((_, i, data) => (data[i] = Math.sin((i / rate) * 880 * Math.PI) * 0.1));
  return toWav(buffer);
}
