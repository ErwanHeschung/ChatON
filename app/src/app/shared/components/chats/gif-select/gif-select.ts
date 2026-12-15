import {
  afterNextRender,
  ChangeDetectionStrategy,
  Component,
  computed,
  DestroyRef,
  ElementRef,
  inject,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { invoke } from '@tauri-apps/api/core';

interface Gif {
  preview: string;
  full: string;
  width: number;
  height: number;
  title: string;
}

interface GifPage {
  results: (Gif & { src?: string })[];
  next: string;
}

/**
 * GIF search through my instance (spec/federation.md § 3, GIF). Core fetches every image: the
 * webview shows blob URLs. The pick is emitted as a file and sent like any attachment.
 */
@Component({
  selector: 'app-gif-select',
  templateUrl: './gif-select.html',
  styleUrl: './gif-select.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class GifSelect {
  /** Who to credit: "GIPHY", "KLIPY"… */
  public readonly provider = input.required<string>();
  public readonly pick = output<File>();

  protected readonly gifs = signal<(Gif & { src: string })[]>([]);
  /** Masonry: each GIF goes under the shorter column, so a new page never moves the ones above. */
  protected readonly columns = computed(() => {
    const cols: (Gif & { src: string })[][] = [[], []];
    const heights = [0, 0];
    for (const g of this.gifs()) {
      const i = heights[0] <= heights[1] ? 0 : 1;
      cols[i].push(g);
      heights[i] += g.width ? g.height / g.width : 1;
    }
    return cols;
  });
  protected readonly state = signal<'idle' | 'loading' | 'error' | 'sending'>('loading');
  private next = '';
  private query = '';
  private timer?: ReturnType<typeof setTimeout>;
  /** Bumped on each new search: a late page of an older one is dropped. */
  private run = 0;
  private readonly urls: string[] = [];
  private readonly search = viewChild.required<ElementRef<HTMLInputElement>>('search');

  constructor() {
    void this.load(true);
    afterNextRender(() => this.search().nativeElement.focus());
    inject(DestroyRef).onDestroy(() => {
      clearTimeout(this.timer);
      this.urls.forEach((u) => URL.revokeObjectURL(u));
    });
  }

  protected typed(value: string): void {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.query = value.trim();
      void this.load(true);
    }, 300);
  }

  /** Near the bottom: the next page. */
  protected scrolled(list: HTMLElement): void {
    if (list.scrollTop + list.clientHeight >= list.scrollHeight - 200) {
      void this.load(false);
    }
  }

  protected async choose(gif: Gif): Promise<void> {
    if (this.state() === 'sending') return;
    this.state.set('sending');
    try {
      const bytes = await invoke<ArrayBuffer>('gif_image', { token: gif.full });
      const name = (gif.title.slice(0, 40).trim() || 'gif').replace(/[\\/:*?"<>|]/g, '');
      this.pick.emit(new File([bytes], `${name}.gif`, { type: 'image/gif' }));
      this.state.set('idle');
    } catch {
      this.state.set('error');
    }
  }

  private async load(fresh: boolean): Promise<void> {
    if (!fresh && (this.state() !== 'idle' || !this.next)) return;
    const run = fresh ? ++this.run : this.run;
    this.state.set('loading');
    try {
      const page = await invoke<GifPage>('gif_search', {
        query: this.query,
        pos: fresh ? '' : this.next,
      });
      const shown = await Promise.all(
        page.results.map(async (g) => {
          const b = await invoke<ArrayBuffer>('gif_image', { token: g.preview });
          const src = URL.createObjectURL(new Blob([b], { type: 'image/gif' }));
          this.urls.push(src);
          return { ...g, src };
        }),
      );
      if (run !== this.run) return;
      this.next = page.next;
      this.gifs.update((g) => (fresh ? shown : [...g, ...shown]));
      this.state.set('idle');
    } catch {
      if (run === this.run) this.state.set('error');
    }
  }
}
