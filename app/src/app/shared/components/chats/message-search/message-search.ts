import {
  afterNextRender,
  ChangeDetectionStrategy,
  Component,
  effect,
  ElementRef,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { DatePipe } from '@angular/common';
import { Router } from '@angular/router';
import { invoke } from '@tauri-apps/api/core';
import { ROUTES } from '@app/app.routes';
import { roomKey } from '@models/Dm.model';
import { SearchHit } from '@models/Message.model';
import { ShellService } from '@services/shell.service';
import { CommunityStore } from '@stores/community.store';
import { DmStore } from '@stores/dm.store';

/** Waits this long after the last key before searching. */
const DEBOUNCE_MS = 250;

/** Search in all my messages, on this device; a hit opens its conversation. */
@Component({
  selector: 'app-message-search',
  imports: [DatePipe],
  templateUrl: './message-search.html',
  styleUrl: './message-search.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class MessageSearch {
  protected readonly dm = inject(DmStore);
  private readonly community = inject(CommunityStore);
  private readonly shell = inject(ShellService);
  private readonly router = inject(Router);
  protected readonly query = signal('');
  /** Null: nothing searched yet. */
  protected readonly hits = signal<SearchHit[] | null>(null);

  private readonly field = viewChild.required<ElementRef<HTMLInputElement>>('field');

  constructor() {
    afterNextRender(() => this.field().nativeElement.focus());
    effect((cleanup) => {
      const query = this.query().trim();
      if (!query) {
        this.hits.set(null);
        return;
      }
      const timer = setTimeout(() => {
        invoke<SearchHit[]>('search_messages', { query })
          .then((hits) => this.query().trim() === query && this.hits.set(hits))
          .catch(() => this.hits.set([]));
      }, DEBOUNCE_MS);
      cleanup(() => clearTimeout(timer));
    });
  }

  /** `#channel · Community`, or the conversation's name. */
  protected where(hit: SearchHit): string {
    if (hit.room) return this.dm.title(roomKey(hit.room));
    const community = this.community.communities().find((c) => c.id === hit.community);
    const channel = community?.channels.find((c) => c.id === hit.channel);
    return `#${channel?.name ?? '?'} · ${community?.name ?? '?'}`;
  }

  protected async open(hit: SearchHit): Promise<void> {
    this.shell.network.set(false);
    if (hit.room) {
      await this.router.navigate([ROUTES.CHAT, ROUTES.DMS]);
      await this.dm.select(roomKey(hit.room));
    } else if (hit.community && hit.channel) {
      await this.router.navigate([ROUTES.CHAT, ROUTES.SERVERS]);
      await this.community.select(hit.community);
      await this.community.selectChannel(hit.channel);
    }
    this.shell.focus.set(hit.id);
    this.shell.openChat();
  }
}
