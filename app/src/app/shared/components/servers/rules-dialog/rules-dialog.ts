import { ChangeDetectionStrategy, Component, inject } from '@angular/core';
import { ModalService } from '@services/modal.service';
import { CommunityStore } from '@stores/community.store';

/** The open community's rules, to accept before writing there (spec § 9, Règles de la communauté). */
@Component({
  selector: 'app-rules-dialog',
  templateUrl: './rules-dialog.html',
  styleUrls: ['../community-dialog/community-dialog.scss', './rules-dialog.scss'],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class RulesDialog {
  protected readonly store = inject(CommunityStore);
  protected readonly modal = inject(ModalService);

  protected async accept(): Promise<void> {
    if (await this.store.acceptRules()) this.modal.close();
  }
}
