import { ChangeDetectionStrategy, Component, inject, signal } from '@angular/core';
import { Select, SelectOption } from '@components/select/select';
import { REPORT_REASONS, ReportReason } from '@models/Community.model';
import { ModalService } from '@services/modal.service';
import { CommunityStore } from '@stores/community.store';

/** What each NIP-56 reason reads as. */
export const REPORT_LABELS: Record<ReportReason, string> = {
  spam: $localize`:@@report.spam:Spam`,
  profanity: $localize`:@@report.profanity:Hate or harassment`,
  nudity: $localize`:@@report.nudity:Sexual content`,
  impersonation: $localize`:@@report.impersonation:Impersonation`,
  illegal: $localize`:@@report.illegal:Illegal content`,
  malware: $localize`:@@report.malware:Malware or scam`,
  other: $localize`:@@report.other:Something else`,
};

/** Reports a channel message to the community's moderators (spec § 9, Modération). */
@Component({
  selector: 'app-report-dialog',
  imports: [Select, SelectOption],
  templateUrl: './report-dialog.html',
  styleUrls: [
    '../../servers/community-dialog/community-dialog.scss',
    '../../servers/moderate-dialog/moderate-dialog.scss',
  ],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ReportDialog {
  protected readonly store = inject(CommunityStore);
  protected readonly modal = inject(ModalService);
  protected readonly reasons = REPORT_REASONS;
  protected readonly labels = REPORT_LABELS;
  protected readonly state = signal<'idle' | 'sending' | 'failed'>('idle');

  protected async send(reason: string, note: string): Promise<void> {
    this.state.set('sending');
    const ok = await this.store.report(reason as ReportReason, note.trim());
    if (ok) this.modal.close();
    else this.state.set('failed');
  }
}
