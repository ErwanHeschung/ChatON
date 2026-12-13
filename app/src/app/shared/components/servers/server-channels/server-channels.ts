import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  OnDestroy,
  OnInit,
  signal,
} from '@angular/core';
import {
  CdkDrag,
  CdkDragDrop,
  CdkDropList,
  CdkDropListGroup,
  moveItemInArray,
  transferArrayItem,
} from '@angular/cdk/drag-drop';
import { ConnectedPosition } from '@angular/cdk/overlay';
import { CdkContextMenuTrigger, CdkMenu, CdkMenuItem, CdkMenuTrigger } from '@angular/cdk/menu';
import {
  LucideArrowRightLeft,
  LucideChevronDown,
  LucideChevronRight,
  LucideDynamicIcon,
  LucideEllipsis,
  LucideHash,
  LucideHeadphoneOff,
  LucideHeadphones,
  LucideLock,
  LucideMessagesSquare,
  LucideMic,
  LucideMicOff,
  LucidePhoneOff,
  LucidePlus,
  LucideSettings,
  LucideVolume2,
  LucideCalendarDays,
} from '@lucide/angular';
import { ChannelDialog } from '@components/servers/channel-dialog/channel-dialog';
import { PawTrail } from '@components/paw-trail/paw-trail';
import { ServerBanner } from '@components/servers/server-banner/server-banner';
import { UserCard } from '@components/users/user-card/user-card';
import { ProfileDirective } from '@directives/profile';
import { Category, Channel } from '@models/Community.model';
import { UserShort } from '@models/User.model';
import { VoiceAction } from '@models/Voice.model';
import { ModalService } from '@services/modal.service';
import { EventsDialog } from '@components/servers/events-dialog/events-dialog';
import { ShellService } from '@services/shell.service';
import { CommunityStore } from '@stores/community.store';
import { ConnectedUserStore } from '@stores/connected-user.store';
import { DmStore } from '@stores/dm.store';
import { VoiceStore } from '@stores/voice.store';

/**
 * Sidebar of the server view: the open community's channels, text and voice, in their
 * categories. With manage_channels: add, set up, and drag to arrange (spec § 9).
 */
@Component({
  selector: 'app-server-channels',
  imports: [
    CdkContextMenuTrigger,
    CdkMenu,
    CdkMenuItem,
    CdkMenuTrigger,
    CdkDrag,
    CdkDropList,
    CdkDropListGroup,
    LucideDynamicIcon,
    PawTrail,
    ServerBanner,
    UserCard,
    ProfileDirective,
  ],
  templateUrl: './server-channels.html',
  styleUrl: './server-channels.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ServerChannels implements OnInit, OnDestroy {
  protected readonly store = inject(CommunityStore);
  protected readonly voice = inject(VoiceStore);
  private readonly dm = inject(DmStore);
  private readonly user = inject(ConnectedUserStore);
  private readonly shell = inject(ShellService);
  private readonly modal = inject(ModalService);

  public readonly icons = {
    calendar: LucideCalendarDays,
    hash: LucideHash,
    forum: LucideMessagesSquare,
    plus: LucidePlus,
    voice: LucideVolume2,
    settings: LucideSettings,
    chevron: LucideChevronDown,
    lock: LucideLock,
    more: LucideEllipsis,
    mic: LucideMic,
    micOff: LucideMicOff,
    deaf: LucideHeadphones,
    deafOff: LucideHeadphoneOff,
    move: LucideArrowRightLeft,
    next: LucideChevronRight,
    disconnect: LucidePhoneOff,
  };
  protected readonly mutedLabel = $localize`:@@voice-mod.muted:Muted by a moderator`;
  protected readonly deafenedLabel = $localize`:@@voice-mod.deafened:Deafened by a moderator`;
  protected readonly privateLabel = $localize`:@@channel.private:Private channel`;
  protected readonly joinTitle = $localize`:@@channels.join-voice:Join the voice channel`;
  protected readonly insideTitle = $localize`:@@channels.in-voice:You're in this voice channel`;
  /** The section ('' above the categories, or a category id) showing the "new channel" field. */
  public readonly adding = signal<string | null>(null);
  /** The new channel is a voice channel. */
  public readonly addingKind = signal<'text' | 'voice' | 'forum'>('text');

  protected readonly manage = computed(() => this.store.can('manage_channels'));
  /** Categories folded on this device. */
  protected readonly collapsed = signal(new Set<string>());

  /** Channels above the categories (id ''), then each category with its own. */
  protected readonly sections = computed(() => {
    const c = this.store.current();
    if (!c) return [];
    const known = (ch: Channel) => c.categories.some((k) => k.id === ch.category);
    return [
      {
        id: '',
        category: null as Category | null,
        channels: c.channels.filter((ch) => !known(ch)),
      },
      ...c.categories.map((k) => ({
        id: k.id,
        category: k as Category | null,
        channels: c.channels.filter((ch) => ch.category === k.id),
      })),
    ];
  });

  constructor() {
    effect(() => {
      const community = this.store.selected();
      if (community) void this.voice.checkAvailable(community);
    });
    // Handles of whoever is in a voice channel.
    effect(() => {
      for (const channel of this.store.current()?.channels ?? []) {
        channel.participants.forEach((pk) => void this.dm.resolve(pk));
      }
    });
  }

  ngOnInit(): void {
    this.store
      .load()
      .then(() => this.store.select())
      .catch(() => undefined);
  }

  ngOnDestroy(): void {
    // Back to DMs: the chat shows the DM again.
    void this.store.selectChannel(null);
  }

  /** The community's upcoming events (spec § 9, Événement). */
  protected events(): void {
    this.modal.open(EventsDialog);
  }

  public open(channel: Channel): void {
    const community = this.store.selected();
    if (channel.voice) {
      if (community && this.voice.channel() !== channel.id) {
        void this.voice.joinChannel(community, channel.id);
      }
      return;
    }
    void this.store.selectChannel(channel.id);
    this.shell.openChat();
  }

  /** Live from my own room when I'm in it, else from the relay (39004). */
  public participants(channel: Channel): UserShort[] {
    const state = this.voice.state();
    const live = this.voice.channel() === channel.id && state ? state.participants : null;
    return (live ?? channel.participants).map((pk) => ({
      id: pk,
      username: this.dm.label(pk),
      picture: this.dm.peers()[pk]?.picture,
    }));
  }

  /* --- VOICE MODERATION (spec § 11, Modération vocale) --- */
  /** Someone else, and I may mute or move people in this channel. */
  protected moderable(channel: Channel, pubkey: string): boolean {
    return (
      !this.isMe(pubkey) &&
      (this.store.canIn(channel, 'mute_members') || this.store.canIn(channel, 'move_members'))
    );
  }

  /** Beside the item, else under it (a phone): never over the item that opened it. */
  protected readonly submenuAt: ConnectedPosition[] = [
    { originX: 'end', originY: 'top', overlayX: 'start', overlayY: 'top' },
    { originX: 'end', originY: 'bottom', overlayX: 'end', overlayY: 'top' },
  ];

  /** The other voice channels I may move people into. */
  protected moveTargets(channel: Channel): Channel[] {
    const all = this.store.current()?.channels ?? [];
    return all.filter((c) => c.voice && c.id !== channel.id && this.store.canIn(c, 'move_members'));
  }

  protected moderateVoice(
    channel: Channel,
    pubkey: string,
    action: VoiceAction,
    to?: string,
  ): void {
    void this.store.moderateVoice(channel.id, pubkey, action, to);
  }

  /** Shares a screen (known once I'm in the channel). */
  public live(pubkey: string): boolean {
    return !!this.voice.state()?.sharing.includes(pubkey);
  }

  public speaking(pubkey: string): boolean {
    return !!this.voice.state()?.speaking.includes(pubkey);
  }

  public isMe(pubkey: string): boolean {
    return pubkey === this.user.user()?.pubkey;
  }

  public addChannel(input: HTMLInputElement): void {
    const name = input.value.trim();
    if (name) {
      const kind = this.addingKind();
      void this.store.createChannel(name, kind, this.adding() || null).then((ok) => {
        if (!ok) return;
        input.value = '';
        this.adding.set(null);
        this.addingKind.set('text');
      });
    }
  }

  protected toggleAdding(section: string): void {
    this.adding.update((open) => (open === section ? null : section));
    this.collapsed.update((s) => (s.delete(section) ? new Set(s) : s));
  }

  protected toggleCategory(id: string): void {
    this.collapsed.update((s) => {
      const next = new Set(s);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }

  /** Still shown in a folded category: the open channel, the voice room I'm in. */
  protected active(channel: Channel): boolean {
    return channel.id === this.store.channel() || channel.id === this.voice.channel();
  }

  protected editChannel(channel: string): void {
    this.shell.editing.set({ channel });
    this.modal.open(ChannelDialog);
  }

  protected editCategory(category: string): void {
    this.shell.editing.set({ category });
    this.modal.open(ChannelDialog);
  }

  /** A channel dropped in a section: the whole order goes to the relay. */
  protected drop(e: CdkDragDrop<string>): void {
    const sections = this.sections().map((s) => ({ id: s.id, ids: s.channels.map((c) => c.id) }));
    const from = sections.find((s) => s.id === e.previousContainer.data);
    const to = sections.find((s) => s.id === e.container.data);
    if (!from || !to || (from === to && e.previousIndex === e.currentIndex)) return;
    if (from === to) {
      moveItemInArray(to.ids, e.previousIndex, e.currentIndex);
    } else {
      transferArrayItem(from.ids, to.ids, e.previousIndex, e.currentIndex);
    }
    void this.store.arrange(
      sections.flatMap((s) => s.ids.map((id) => ({ id, category: s.id || null }))),
    );
  }
}
