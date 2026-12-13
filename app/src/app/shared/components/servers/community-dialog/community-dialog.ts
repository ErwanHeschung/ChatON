import { ChangeDetectionStrategy, Component, inject, signal } from '@angular/core';
import { Router } from '@angular/router';
import { ROUTES } from '@app/app.routes';
import { DirectoryEntry } from '@models/Community.model';
import { ModalService } from '@services/modal.service';
import { CommunityStore } from '@stores/community.store';

/** "+" of the community rail: create a community, or join one with an invite. */
@Component({
  selector: 'app-community-dialog',
  templateUrl: './community-dialog.html',
  styleUrl: './community-dialog.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class CommunityDialog {
  protected readonly store = inject(CommunityStore);
  private readonly modal = inject(ModalService);
  private readonly router = inject(Router);

  public readonly busy = signal(false);
  /** The directory just read; null: not yet, or it failed. */
  public readonly found = signal<DirectoryEntry[] | null>(null);
  public readonly exploreFailed = signal(false);

  public isMember(id: string): boolean {
    return this.store.communities().some((c) => c.id === id);
  }

  public async explore(instance: string): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    const list = await this.store.explore(instance.trim());
    this.busy.set(false);
    this.found.set(list);
    this.exploreFailed.set(list === null);
  }

  public async join(invite: string): Promise<void> {
    if (this.busy()) return;
    this.busy.set(true);
    const ok = await this.store.join(invite);
    this.busy.set(false);
    if (ok) {
      this.modal.close();
      void this.router.navigate([ROUTES.CHAT, ROUTES.SERVERS]);
    }
  }

  public async submit(action: 'create' | 'join', input: HTMLInputElement): Promise<void> {
    const value = input.value.trim();
    if (!value || this.busy()) {
      return;
    }
    if (action === 'join') return this.join(value);
    this.busy.set(true);
    const ok = await this.store.create(value);
    this.busy.set(false);
    if (ok) {
      this.modal.close();
      void this.router.navigate([ROUTES.CHAT, ROUTES.SERVERS]);
    }
  }
}
