import {
  ChangeDetectionStrategy,
  Component,
  computed,
  DestroyRef,
  ElementRef,
  inject,
  input,
  signal,
  viewChild,
} from '@angular/core';
import { LucideDynamicIcon, LucidePause, LucidePlay } from '@lucide/angular';

/** Bigger sounds aren't decoded to measure them: their own header is right. */
const MAX_DECODE = 16 * 1024 * 1024;

/** The one playing: starting another pauses it. */
let playing: HTMLAudioElement | null = null;

/** 16-bit mono PCM: a WAV has an exact length and seeks anywhere, in every webview. */
export function toWav(buffer: AudioBuffer): Blob {
  const n = buffer.length;
  const channels = Array.from({ length: buffer.numberOfChannels }, (_, c) =>
    buffer.getChannelData(c),
  );
  const view = new DataView(new ArrayBuffer(44 + n * 2));
  const text = (at: number, s: string): void =>
    [...s].forEach((c, i) => view.setUint8(at + i, c.charCodeAt(0)));
  text(0, 'RIFF');
  view.setUint32(4, 36 + n * 2, true);
  text(8, 'WAVEfmt ');
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true); // PCM
  view.setUint16(22, 1, true); // mono
  view.setUint32(24, buffer.sampleRate, true);
  view.setUint32(28, buffer.sampleRate * 2, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  text(36, 'data');
  view.setUint32(40, n * 2, true);
  for (let i = 0; i < n; i++) {
    const v = channels.reduce((sum, ch) => sum + ch[i], 0) / channels.length;
    view.setInt16(44 + i * 2, Math.max(-1, Math.min(1, v)) * 0x7fff, true);
  }
  return new Blob([view], { type: 'audio/wav' });
}

const clock = (s: number): string =>
  `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;

/** Plays a voice message or any sound, drawn by the app instead of the webview's player. */
@Component({
  selector: 'app-audio-player',
  imports: [LucideDynamicIcon],
  templateUrl: './audio-player.html',
  styleUrl: './audio-player.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class AudioPlayer {
  public readonly src = input.required<string>();
  protected readonly icons = { play: LucidePlay, pause: LucidePause };
  protected readonly playLabel = $localize`:@@audio.play:Play`;
  protected readonly pauseLabel = $localize`:@@audio.pause:Pause`;
  protected readonly seekLabel = $localize`:@@audio.seek:Position in the audio`;
  protected readonly paused = signal(true);
  protected readonly time = signal(0);
  /** What the media element says: WebKit gets a recorded WebM's wrong until its end. */
  private readonly reported = signal(0);
  /** Measured by decoding the file. */
  private readonly measured = signal<number | null>(null);
  protected readonly duration = computed(() => this.measured() ?? this.reported());
  /** Elapsed while playing or paused midway, else the length. */
  protected readonly shown = computed(() =>
    clock(this.paused() && this.time() === 0 ? this.duration() : this.time()),
  );
  protected readonly label = computed(() => `${clock(this.time())} / ${clock(this.duration())}`);
  protected readonly progress = computed(() =>
    this.duration() ? `${(this.time() / this.duration()) * 100}%` : '0%',
  );
  private readonly audio = viewChild.required<ElementRef<HTMLAudioElement>>('audio');
  /** A WAV of the sound, played instead when its own file can't be measured or sought. */
  protected readonly wav = signal<string | null>(null);
  private decoded = '';
  private frame = 0;
  /** The thumb is held: following the sound would pull it back. */
  protected dragging = false;

  public constructor() {
    inject(DestroyRef).onDestroy(() => {
      cancelAnimationFrame(this.frame);
      this.dropWav();
    });
  }

  protected toggle(): void {
    const audio = this.audio().nativeElement;
    if (!audio.paused) return audio.pause();
    if (playing && playing !== audio) playing.pause();
    playing = audio;
    void audio.play();
  }

  protected seek(event: Event): void {
    const t = +(event.target as HTMLInputElement).value;
    this.audio().nativeElement.currentTime = t;
    this.time.set(t);
  }

  protected async meta(): Promise<void> {
    const audio = this.audio().nativeElement;
    if (Number.isFinite(audio.duration)) this.reported.set(audio.duration);
    const src = this.src();
    if (this.decoded === src) return;
    this.decoded = src;
    this.measured.set(null);
    this.dropWav();
    try {
      const data = await (await fetch(src)).arrayBuffer();
      if (data.byteLength > MAX_DECODE) return;
      const buffer = await new OfflineAudioContext(1, 1, 48000).decodeAudioData(data);
      if (this.decoded !== src) return;
      this.measured.set(buffer.duration);
      // MediaRecorder's WebM has no index: WebKit misreports its length and can't seek in it.
      const reported = audio.duration;
      if (
        buffer.length &&
        (!Number.isFinite(reported) || Math.abs(reported - buffer.duration) > 0.25)
      ) {
        const at = audio.currentTime;
        const resume = !audio.paused;
        this.wav.set(URL.createObjectURL(toWav(buffer)));
        audio.addEventListener(
          'loadedmetadata',
          () => {
            audio.currentTime = at;
            if (resume) void audio.play();
          },
          { once: true },
        );
      }
    } catch {
      // Not decodable here: the element's own duration stays.
    }
  }

  /** Follows the sound every frame: `timeupdate` only comes every 250 ms. */
  protected started(): void {
    this.paused.set(false);
    const audio = this.audio().nativeElement;
    const step = (): void => {
      if (!this.dragging) this.time.set(audio.currentTime);
      this.frame = requestAnimationFrame(step);
    };
    cancelAnimationFrame(this.frame);
    step();
  }

  protected stopped(): void {
    cancelAnimationFrame(this.frame);
    this.paused.set(true);
    this.time.set(this.audio().nativeElement.currentTime);
  }

  protected ended(): void {
    this.audio().nativeElement.currentTime = 0;
    this.time.set(0);
  }

  /** Also when the copy won't play here: back to the file itself. */
  protected dropWav(): void {
    const url = this.wav();
    if (url) URL.revokeObjectURL(url);
    this.wav.set(null);
  }
}
