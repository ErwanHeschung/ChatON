import { ChangeDetectionStrategy, Component, computed, inject, OnInit } from '@angular/core';
import { Router } from '@angular/router';
import { LucideAtSign, LucideDynamicIcon, LucideHash, LucideInbox } from '@lucide/angular';
import { ROUTES } from '@app/app.routes';
import { Avatar } from '@components/avatar/avatar';
import { UserCard } from '@components/users/user-card/user-card';
import { Channel, Community } from '@models/Community.model';
import { Conversation, roomKey } from '@models/Dm.model';
import { ShellService } from '@services/shell.service';
import { CommunityStore } from '@stores/community.store';
import { DmStore } from '@stores/dm.store';

/**
 * Home: what's new for me, wherever it is. New private messages first, then each community's
 * unread channels, those that mention me on top. A row opens the conversation where it lives.
 */
@Component({
  selector: 'app-activity',
  imports: [Avatar, UserCard, LucideDynamicIcon],
  templateUrl: './activity.html',
  styleUrl: './activity.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ActivityList implements OnInit {
  protected readonly dm = inject(DmStore);
  protected readonly community = inject(CommunityStore);
  private readonly router = inject(Router);
  private readonly shell = inject(ShellService);
  protected readonly icons = { hash: LucideHash, at: LucideAtSign, inbox: LucideInbox };

  /** Communities with unread channels, those with mentions first. */
  protected readonly groups = computed(() =>
    this.community
      .communities()
      .map((c) => ({
        community: c,
        channels: c.channels
          .filter((ch) => ch.unread && !ch.voice)
          .sort((a, b) => b.mentions - a.mentions),
      }))
      .filter((g) => g.channels.length)
      .sort((a, b) => mentions(b.channels) - mentions(a.channels)),
  );

  protected readonly empty = computed(
    () => !this.groups().length && !this.dm.unreadChats().length && !this.dm.requests().length,
  );

  ngOnInit(): void {
    this.dm.load().catch(() => undefined);
    this.community.load().catch(() => undefined);
  }

  protected key(conversation: Conversation): string {
    return roomKey(conversation.room);
  }

  protected async openDm(conversation: Conversation | null): Promise<void> {
    await this.router.navigate([ROUTES.CHAT, ROUTES.DMS]);
    if (conversation) {
      await this.dm.select(this.key(conversation));
      this.shell.openChat();
    }
  }

  protected async openChannel(community: Community, channel: Channel): Promise<void> {
    await this.router.navigate([ROUTES.CHAT, ROUTES.SERVERS]);
    await this.community.select(community.id);
    await this.community.selectChannel(channel.id);
    if (channel.mentions) {
      const mention = this.community
        .messages()
        .filter((m) => m.mention)
        .at(-1);
      if (mention) this.shell.focus.set(mention.id);
    }
    this.shell.openChat();
  }
}

const mentions = (channels: Channel[]) => channels.reduce((n, c) => n + c.mentions, 0);
