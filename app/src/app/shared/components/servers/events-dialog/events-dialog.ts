import { DatePipe } from '@angular/common';
import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { ChannelMessage } from '@models/Community.model';
import { ModalService } from '@services/modal.service';
import { ShellService } from '@services/shell.service';
import { CommunityStore } from '@stores/community.store';

/** The selected community's events not over yet, in the channels I read. */
@Component({
  selector: 'app-events-dialog',
  imports: [DatePipe],
  templateUrl: './events-dialog.html',
  styleUrls: ['../community-dialog/community-dialog.scss', './events-dialog.scss'],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class EventsDialog {
  protected readonly store = inject(CommunityStore);
  protected readonly modal = inject(ModalService);
  private readonly shell = inject(ShellService);
  protected readonly events = signal<ChannelMessage[] | null>(null);
  protected readonly channelName = computed(() => {
    const names = new Map((this.store.current()?.channels ?? []).map((c) => [c.id, c.name]));
    return (id: string) => names.get(id) ?? '';
  });

  constructor() {
    void this.store.upcoming().then((e) => this.events.set(e));
  }

  /** Its channel, where it was announced. */
  protected async open(e: ChannelMessage): Promise<void> {
    this.modal.close();
    await this.store.selectChannel(e.channel);
    this.shell.openChat();
  }
}
