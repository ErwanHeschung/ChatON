import { ChangeDetectionStrategy, Component, inject, signal } from '@angular/core';
import { DateTime, nextHour } from '@components/date-time/date-time';
import { ModalService } from '@services/modal.service';
import { CommunityStore } from '@stores/community.store';

/** `datetime-local` value → unix seconds; null if empty. */
const seconds = (local: string) => (local ? Math.floor(new Date(local).getTime() / 1000) : null);

/** Announces an event in the open channel (spec § 9, Événement). */
@Component({
  selector: 'app-event-dialog',
  imports: [DateTime],
  templateUrl: './event-dialog.html',
  styleUrls: [
    '../../servers/community-dialog/community-dialog.scss',
    '../poll-dialog/poll-dialog.scss',
  ],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class EventDialog {
  private readonly store = inject(CommunityStore);
  protected readonly modal = inject(ModalService);
  /** Starts at the next whole hour until changed. */
  protected readonly startAt = nextHour();
  protected readonly state = signal<'idle' | 'saving' | 'order' | 'error'>('idle');

  protected async confirm(
    title: string,
    text: string,
    start: string,
    end: string,
    location: string,
  ): Promise<void> {
    const [from, to] = [seconds(start), seconds(end)];
    if (!title.trim() || from === null) return;
    if (to !== null && to <= from) return this.state.set('order');
    this.state.set('saving');
    const ok = await this.store.postEvent({
      title: title.trim(),
      text,
      start: from,
      end: to,
      location: location.trim() || null,
    });
    if (ok) this.modal.close();
    else this.state.set('error');
  }
}
