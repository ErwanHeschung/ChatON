import { ChangeDetectionStrategy, Component, inject, signal } from '@angular/core';
import { Select, SelectOption } from '@components/select/select';
import { DurationPipe } from '@pipes/duration.pipe';
import { ModalService } from '@services/modal.service';
import { CommunityStore } from '@stores/community.store';

/** How long a poll stays open, in seconds; 0: until deleted. */
const LENGTHS = [0, 3600, 86400, 259200, 604800];

/** Asks a question in the open channel, with 2 to 10 options (spec § 9, Sondage). */
@Component({
  selector: 'app-poll-dialog',
  imports: [DurationPipe, Select, SelectOption],
  templateUrl: './poll-dialog.html',
  styleUrls: ['../../servers/community-dialog/community-dialog.scss', './poll-dialog.scss'],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class PollDialog {
  private readonly store = inject(CommunityStore);
  protected readonly modal = inject(ModalService);

  protected readonly lengths = LENGTHS;
  protected readonly options = signal(['', '']);
  protected readonly state = signal<'idle' | 'saving' | 'error'>('idle');

  protected setOption(i: number, value: string): void {
    this.options.update((o) => o.map((v, j) => (j === i ? value : v)));
  }

  protected addOption(): void {
    this.options.update((o) => (o.length < 10 ? [...o, ''] : o));
  }

  protected removeOption(i: number): void {
    this.options.update((o) => (o.length > 2 ? o.filter((_, j) => j !== i) : o));
  }

  protected async confirm(question: string, multiple: boolean, length: string): Promise<void> {
    const options = this.options()
      .map((o) => o.trim())
      .filter(Boolean);
    if (!question.trim() || options.length < 2) return;
    this.state.set('saving');
    const seconds = Number(length);
    const endsAt = seconds ? Math.floor(Date.now() / 1000) + seconds : null;
    if (await this.store.postPoll(question.trim(), options, multiple, endsAt)) this.modal.close();
    else this.state.set('error');
  }
}
