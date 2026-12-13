import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { DatePipe } from '@angular/common';
import { ConnectedPosition, OverlayModule } from '@angular/cdk/overlay';
import {
  LucideArrowLeft,
  LucideDynamicIcon,
  LucideGlobe,
  LucideHash,
  LucideLock,
  LucidePhone,
  LucidePin,
  LucidePinOff,
  LucideSearch,
  LucideUsers,
} from '@lucide/angular';
import { Avatar } from '@components/avatar/avatar';
import { MessageSearch } from '@components/chats/message-search/message-search';
import { StatusDot } from '@components/users/status-dot/status-dot';
import { STATUS_LABELS } from '@models/Presence.model';
import { PresenceStore } from '@stores/presence.store';
import { ShellService } from '@services/shell.service';
import { CommunityStore } from '@stores/community.store';
import { DmStore } from '@stores/dm.store';
import { VoiceStore } from '@stores/voice.store';

/** Top of the sheet: what's open (channel, person, group), back on phones, call, members toggle. */
@Component({
  selector: 'app-chat-header',
  imports: [Avatar, DatePipe, LucideDynamicIcon, MessageSearch, OverlayModule, StatusDot],
  templateUrl: './chat-header.html',
  styleUrl: './chat-header.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ChatHeader {
  protected readonly shell = inject(ShellService);
  protected readonly presence = inject(PresenceStore);
  protected readonly statusLabels = STATUS_LABELS;
  protected readonly voice = inject(VoiceStore);
  protected readonly dm = inject(DmStore);
  protected readonly icons = {
    call: LucidePhone,
    back: LucideArrowLeft,
    hash: LucideHash,
    lock: LucideLock,
    members: LucideUsers,
    network: LucideGlobe,
    pin: LucidePin,
    unpin: LucidePinOff,
    search: LucideSearch,
  };
  protected readonly community = inject(CommunityStore);
  /** The open channel's pinned messages, newest first (spec § 9, Messages). */
  protected readonly pinned = computed(() =>
    this.community
      .messages()
      .filter((m) => m.pinned)
      .reverse(),
  );
  protected readonly canPin = computed(() => {
    const channel = this.community
      .current()
      ?.channels.find((c) => c.id === this.community.channel());
    return !!channel && this.community.canIn(channel, 'manage_messages');
  });
  protected readonly showPins = signal(false);
  protected readonly showSearch = signal(false);

  /** A hit opens its conversation: the panel goes away. */
  protected closeOnHit(event: MouseEvent): void {
    if ((event.target as HTMLElement).closest('.hit')) this.showSearch.set(false);
  }
  /** Under the button, right-aligned. */
  protected readonly pinsAt: ConnectedPosition[] = [
    { originX: 'end', originY: 'bottom', overlayX: 'end', overlayY: 'top', offsetY: 8 },
  ];

  protected iso(at: number): string {
    return new Date(at * 1000).toISOString();
  }
  protected readonly callTitle = $localize`:@@header.call:Start a voice call`;
  protected readonly inCallTitle = $localize`:@@header.in-call:You're in this call`;

  /** Shows a pinned message in the channel. */
  protected locate(id: string): void {
    this.showPins.set(false);
    this.shell.focus.set(id);
  }
}
