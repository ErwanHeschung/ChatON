import {
  ChangeDetectionStrategy,
  Component,
  computed,
  OnDestroy,
  output,
  signal,
} from '@angular/core';
import { LucideDynamicIcon, LucideMic, LucideSend, LucideX } from '@lucide/angular';

/** A voice message stops by itself after this long. */
const MAX_MS = 5 * 60 * 1000;
/** What the webview can record, best first: Opus in WebM (Chromium, WebKitGTK), else MP4. */
const TYPES = ['audio/webm;codecs=opus', 'audio/ogg;codecs=opus', 'audio/mp4'];

/** Records a voice message; it goes out as an audio file, encrypted like any other. */
@Component({
  selector: 'app-voice-recorder',
  imports: [LucideDynamicIcon],
  templateUrl: './voice-recorder.html',
  styleUrl: './voice-recorder.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class VoiceRecorder implements OnDestroy {
  public readonly recorded = output<File>();
  protected readonly icons = { mic: LucideMic, send: LucideSend, cancel: LucideX };
  /** Seconds since recording started; null: not recording. */
  protected readonly elapsed = signal<number | null>(null);
  /** `m:ss` while recording. */
  protected readonly clock = computed(() => {
    const s = this.elapsed();
    return s === null ? null : `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`;
  });
  protected readonly failed = signal(false);
  protected readonly recordTitle = $localize`:@@voice-message.record:Record a voice message`;
  protected readonly failedTitle = $localize`:@@voice-message.no-mic:No microphone: check that ChatON may use it, then try again`;
  private recorder: MediaRecorder | null = null;
  private timer: ReturnType<typeof setInterval> | undefined;

  protected async start(): Promise<void> {
    this.failed.set(false);
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      const mimeType = TYPES.find((t) => MediaRecorder.isTypeSupported(t)) ?? '';
      const recorder = new MediaRecorder(stream, mimeType ? { mimeType } : {});
      const chunks: Blob[] = [];
      recorder.ondataavailable = (e) => chunks.push(e.data);
      recorder.onstop = () => {
        stream.getTracks().forEach((t) => t.stop());
        if (this.recorder !== recorder) return; // cancelled
        this.recorder = null;
        const type = recorder.mimeType.split(';')[0] || 'audio/webm';
        const ext = type.split('/')[1] === 'mp4' ? 'm4a' : type.split('/')[1];
        this.recorded.emit(new File(chunks, `voice-message.${ext}`, { type }));
      };
      this.recorder = recorder;
      recorder.start();
      const started = Date.now();
      this.elapsed.set(0);
      this.timer = setInterval(() => {
        const ms = Date.now() - started;
        this.elapsed.set(Math.floor(ms / 1000));
        if (ms >= MAX_MS) this.stop();
      }, 250);
    } catch {
      this.failed.set(true);
    }
  }

  /** Sends what was recorded. */
  protected stop(): void {
    clearInterval(this.timer);
    this.elapsed.set(null);
    this.recorder?.stop();
  }

  protected cancel(): void {
    const recorder = this.recorder;
    this.recorder = null;
    clearInterval(this.timer);
    this.elapsed.set(null);
    recorder?.stop();
  }

  public ngOnDestroy(): void {
    this.cancel();
  }
}
