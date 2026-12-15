import {
  ChangeDetectionStrategy,
  Component,
  inject,
  OnDestroy,
  OnInit,
  signal,
} from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { LucideChevronRight, LucideDynamicIcon, LucidePlus } from '@lucide/angular';
import { UserCard } from '@components/users/user-card/user-card';
import { GroupDialog } from '@components/chats/group-dialog/group-dialog';
import { Conversation, roomKey } from '@models/Dm.model';
import { UserShort } from '@models/User.model';
import { ModalService } from '@services/modal.service';
import { ShellService } from '@services/shell.service';
import { DmStore } from '@stores/dm.store';

/** Sidebar of the DM view: find `@pseudo@instance`, list conversations. */
@Component({
  selector: 'app-dm-list',
  imports: [UserCard, LucideDynamicIcon, NgTemplateOutlet],
  templateUrl: './dm-list.html',
  styleUrl: './dm-list.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class DmList implements OnInit, OnDestroy {
  public readonly dm = inject(DmStore);
  private readonly modal = inject(ModalService);
  private readonly shell = inject(ShellService);
  protected readonly newIcon = LucidePlus;
  protected readonly chevronIcon = LucideChevronRight;

  ngOnInit(): void {
    this.dm.load().catch(() => undefined);
  }

  ngOnDestroy(): void {
    void this.dm.select(null);
  }

  /** Not even shaped like pseudo@instance: said before asking anyone. */
  protected readonly malformed = signal(false);

  public search(input: HTMLInputElement): void {
    const handle = input.value.trim();
    this.malformed.set(handle !== '' && !/^@?[^@\s]+@[^@\s]+$/.test(handle));
    if (handle && !this.malformed()) {
      void this.dm.search(handle).then(() => {
        if (!this.dm.searchError()) {
          input.value = '';
          this.shell.openChat();
        }
      });
    }
  }

  public open(conversation: Conversation): void {
    void this.dm.select(this.key(conversation));
    this.shell.openChat();
  }

  public key(conversation: Conversation): string {
    return roomKey(conversation.room);
  }

  public card(conversation: Conversation): UserShort {
    return this.dm.card(this.key(conversation));
  }

  public newGroup(): void {
    this.dm.setGroupDraft([]);
    this.modal.open(GroupDialog);
  }
}
