import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  signal,
  untracked,
} from '@angular/core';
import {
  LucideClock,
  LucideDynamicIcon,
  LucideLogOut,
  LucideMessagesSquare,
  LucideScrollText,
  LucideWifiOff,
} from '@lucide/angular';
import { DatePipe } from '@angular/common';
import { RouterOutlet } from '@angular/router';
import { Chat } from '@components/chats/chat/chat';
import { ChatHeader } from '@components/chats/chat-header/chat-header';
import { RequestBanner } from '@components/chats/request-banner/request-banner';
import { KeyBanner } from '@components/chats/key-banner/key-banner';
import { Network } from '@components/network/network';
import { CommunityRail } from '@components/community-rail/community-rail';
import { UserPanel } from '@components/users/user-panel/user-panel';
import { UsersList } from '@components/users/users-list/users-list';
import { Settings } from '@components/settings/settings';
import { ServerSettings } from '@components/servers/server-settings/server-settings';
import { CallBanner } from '@components/voice/call-banner/call-banner';
import { CallStage } from '@components/voice/call-stage/call-stage';
import { ScreenStage } from '@components/voice/screen-stage/screen-stage';
import { VoiceBar } from '@components/voice/voice-bar/voice-bar';
import { RulesDialog } from '@components/servers/rules-dialog/rules-dialog';
import { ModalService } from '@services/modal.service';
import { ShellService } from '@services/shell.service';
import { ChatLayout } from '@layouts/chat/chat.layout';
import { Attachment } from '@models/Media.model';
import { EVERYONE, Permission } from '@models/Community.model';
import { handleText } from '@models/Dm.model';
import { clock } from '@models/Voice.model';
import { MentionCandidate, Message, MessageStatus } from '@models/Message.model';
import { CommunityStore } from '@stores/community.store';
import { ConnectedUserStore } from '@stores/connected-user.store';
import { DmStore } from '@stores/dm.store';
import { VoiceStore } from '@stores/voice.store';

/** The chat shows the open channel in the server view, else the open DM. */
@Component({
  selector: 'app-root-chat',
  imports: [
    DatePipe,
    LucideDynamicIcon,
    ChatLayout,
    CommunityRail,
    ChatHeader,
    RouterOutlet,
    UsersList,
    UserPanel,
    Chat,
    Settings,
    ServerSettings,
    VoiceBar,
    CallBanner,
    ScreenStage,
    CallStage,
    RequestBanner,
    KeyBanner,
    Network,
  ],
  templateUrl: './root-chat.page.html',
  styleUrl: './root-chat.page.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class RootChat {
  public readonly dm = inject(DmStore);
  protected readonly shell = inject(ShellService);
  public readonly community = inject(CommunityStore);
  protected readonly modal = inject(ModalService);
  protected readonly user = inject(ConnectedUserStore);
  protected readonly voice = inject(VoiceStore);

  public readonly inChannel = computed(() => this.community.channel() !== null);
  /** The room I'm talking in sits atop its conversation, or its community's channels. */
  protected readonly onStage = computed(() => {
    const target = this.voice.state()?.target;
    if (target?.type === 'call')
      return !this.inChannel() && this.voice.call()?.key === this.dm.selected();
    return !!target && this.inChannel() && this.community.selected() === target.community;
  });
  /** A forum channel, its threads closed: topics, and a form for a new one (spec § 9, Forum). */
  protected readonly forum = computed(
    () =>
      !this.community.thread() &&
      !!this.community.current()?.channels.find((c) => c.id === this.community.channel())?.forum,
  );

  /** The end of my timeout in the open community, while it runs (spec § 9, Modération). */
  private readonly now = signal(Date.now());
  protected readonly timedOut = computed(() => {
    const until = (this.community.current()?.timeout ?? 0) * 1000;
    return this.inChannel() && until > this.now() ? until : 0;
  });
  /** Rules to accept here before writing (spec § 9, Règles de la communauté). */
  protected readonly rulesPending = computed(() => {
    const c = this.community.current();
    return this.inChannel() && !!c?.rules && !c.rules_accepted;
  });
  private rulesShown: string | undefined;
  protected readonly clock = LucideClock;
  protected readonly rulesIcon = LucideScrollText;
  protected readonly rulesDialog = RulesDialog;
  protected readonly out = LucideLogOut;
  protected readonly threadIcon = LucideMessagesSquare;
  protected readonly offlineIcon = LucideWifiOff;

  constructor() {
    // A message asked for in a thread opens it; one in the channel leaves the thread.
    effect(() => {
      const id = this.shell.focus();
      const message = id && this.community.messages().find((m) => m.id === id);
      if (!message) return;
      const thread = untracked(this.community.thread);
      if (thread !== (message.thread ?? null) && thread !== message.id) {
        untracked(() => this.community.openThread(message.thread ?? null));
      }
    });
    // Show them on arrival, once per community and session; then the banner reopens them.
    effect(() => {
      const id = this.community.current()?.id;
      if (!this.rulesPending() || id === this.rulesShown) return;
      this.rulesShown = id;
      untracked(() => this.modal.open(RulesDialog));
    });
    // Lift the banner when the timeout ends: the relay doesn't announce it.
    effect((cleanup) => {
      const until = this.timedOut();
      if (!until) return;
      const timer = setTimeout(() => this.now.set(Date.now()), until - Date.now() + 500);
      cleanup(() => clearTimeout(timer));
    });
    // Wake `now` when the next DM message expires.
    effect((cleanup) => {
      const now = this.now();
      const at = this.dm.messages().map((m) => (m.expires_at ?? 0) * 1000);
      const next = Math.min(...at.filter((t) => t > now));
      if (next === Infinity) return;
      // A day at most: setTimeout overflows past 24.8 days.
      const timer = setTimeout(
        () => this.now.set(Date.now()),
        Math.min(next - now + 500, 86_400_000),
      );
      cleanup(() => clearTimeout(timer));
    });
  }

  // Newest first for the bottom-up chat list.
  public readonly messages = computed<Message[]>(() => {
    if (!this.inChannel()) {
      // Past their expiration, messages disappear (core deletes them on its next read).
      const now = this.now() / 1000;
      const messages = this.dm.messages().filter((m) => !m.expires_at || m.expires_at > now);
      // A call can be joined until its end arrives, unless I'm in it.
      const ended = new Set(messages.filter((m) => m.call?.ended).map((m) => m.call?.id));
      const started = new Map(
        messages.filter((m) => m.call && !m.call.ended).map((m) => [m.call?.id, m.created_at]),
      );
      const current = this.voice.call()?.id;
      const seen = this.seen();
      const me = this.user.user()?.pubkey;
      const byId = new Map(messages.map((m) => [m.id, m]));
      // Not in a conversation I can't write to any more.
      const open = !this.dm.left();
      const can = { reply: open, react: open, pin: false, thread: false };
      return [...messages].reverse().map((m) => {
        const parent = m.reply_to && byId.get(m.reply_to.id);
        const plain = !m.call && !m.subject && m.timer === null;
        return {
          ...this.message(m.id, m.sender, m.text, m.created_at, m.attachment),
          seen: m.id === seen,
          edited: !!m.edited,
          editable: m.sender === me && !!m.text && !m.call,
          deletable: open && m.sender === me && plain,
          can: plain ? can : undefined,
          reactions: m.reactions,
          reply: m.reply_to && {
            id: m.reply_to.id,
            name: this.dm.label(m.reply_to.author),
            author: m.reply_to.author,
            text: parent ? parent.text || parent.attachment?.name || '' : null,
          },
          preview: m.preview,
          subject: m.subject,
          timer: m.timer,
          call: m.call && {
            ...m.call,
            joinable: !m.call.ended && !ended.has(m.call.id) && current !== m.call.id,
            length:
              m.call.ended && started.has(m.call.id)
                ? clock(m.created_at - (started.get(m.call.id) ?? 0))
                : null,
          },
        };
      });
    }
    const me = this.user.user()?.pubkey;
    const moderator = this.community.can('manage_messages');
    const everything = this.community.messages();
    const byId = new Map(everything.map((m) => [m.id, m]));
    // The channel without its threads, or one thread with its root (spec § 9, Fil).
    const thread = this.community.thread();
    const all = everything.filter((m) =>
      thread ? m.id === thread || m.thread === thread : !m.thread,
    );
    const channel = this.community
      .current()
      ?.channels.find((c) => c.id === this.community.channel());
    // A forum lists its topics by latest activity.
    if (this.forum()) {
      const active = (m: (typeof all)[number]) => m.last_reply ?? m.created_at;
      all.sort((a, b) => active(a) - active(b));
    }
    const has = (p: Permission) =>
      !!channel && this.community.canIn(channel, p) && !this.timedOut();
    const roles = this.community.current()?.all_roles ?? [];
    // What a mention looks like in the text: the handle, the role's name, @everyone.
    const mentionText = (target: string) =>
      target === EVERYONE
        ? '@everyone'
        : /^[0-9a-f]{64}$/.test(target)
          ? handleText(this.dm.handle(target))
          : '@' + (roles.find((r) => r.id === target)?.name ?? target);
    const can = {
      reply: has('send_messages'),
      react: has('add_reactions'),
      pin: has('manage_messages'),
      thread: has('send_messages') && !thread,
    };
    return [...all].reverse().map((m) => {
      const parent = m.reply_to && byId.get(m.reply_to.id);
      return {
        ...this.message(m.id, m.author, m.text, m.created_at, m.attachment),
        deletable: moderator || m.author === me,
        edited: !!m.edited,
        automod: m.automod,
        editable: m.author === me && !!m.text && !this.timedOut(),
        preview: m.preview,
        poll: m.poll,
        schedule: m.schedule,
        reply: m.reply_to && {
          id: m.reply_to.id,
          name: this.dm.label(m.reply_to.author),
          author: m.reply_to.author,
          text: parent ? parent.text || parent.attachment?.name || '' : null,
        },
        reactions: m.reactions,
        pinned: m.pinned,
        mentions: m.mentions.map(mentionText),
        mentionsMe: m.mention,
        can,
        replies: thread ? 0 : m.replies,
        topic: channel?.forum && !m.thread ? (m.subject ?? m.text.slice(0, 100)) : null,
        lastReply: m.last_reply ? new Date(m.last_reply * 1000) : null,
      };
    });
  });

  /** My latest DM that every other member has read (spec § 5, Accusés de lecture). */
  private readonly seen = computed(() => {
    const me = this.user.user()?.pubkey;
    const messages = this.dm.messages();
    const receipts = this.dm.receipts();
    // Each has read their receipt's message (or, unknown here, what came before it).
    const upTo = this.dm
      .room()
      .filter((pk) => pk !== me)
      .map((pk) => {
        const r = receipts.find((r) => r.reader === pk);
        return r ? (messages.find((m) => m.id === r.id)?.created_at ?? r.at) : -1;
      });
    const all = upTo.length ? Math.min(...upTo) : -1;
    return [...messages].reverse().find((m) => m.sender === me && m.created_at <= all)?.id ?? null;
  });

  /** Whom my next message answers. */
  protected readonly replying = computed(() => {
    if (!this.inChannel()) {
      const id = this.dm.replyTo();
      const parent = id && this.dm.messages().find((m) => m.id === id);
      return parent ? this.dm.label(parent.sender) : null;
    }
    const id = this.community.replyTo();
    const parent = id && this.community.messages().find((m) => m.id === id);
    return parent ? this.dm.label(parent.author) : null;
  });

  /** Who `@` may mention in the open channel: members, roles I may ping, @everyone. */
  protected readonly candidates = computed<MentionCandidate[]>(() => {
    const channel = this.community
      .current()
      ?.channels.find((c) => c.id === this.community.channel());
    if (!this.inChannel() || !channel) return [];
    const me = this.user.user()?.pubkey;
    const all = this.community.canIn(channel, 'mention_everyone');
    const people = this.community
      .members()
      .filter((m) => m.pubkey !== me)
      .map((m): MentionCandidate => {
        const label = this.dm.handle(m.pubkey);
        const peer = this.dm.peers()[m.pubkey];
        const text = handleText(label);
        return {
          id: m.pubkey,
          kind: 'person',
          name: peer?.display_name ?? text,
          text,
          picture: peer?.picture,
        };
      });
    const roles = (this.community.current()?.all_roles ?? [])
      .filter((r) => r.id !== EVERYONE && (all || r.attrs.includes('mentionable')))
      .map((r): MentionCandidate => ({
        id: r.id,
        kind: 'role',
        name: r.name,
        text: `@${r.name}`,
        color: r.color,
      }));
    const everyone: MentionCandidate = {
      id: EVERYONE,
      kind: 'everyone',
      name: '@everyone',
      text: '@everyone',
    };
    return [...people, ...roles, ...(all ? [everyone] : [])];
  });

  public send({ text, mentions }: { text: string; mentions: string[] }): void {
    void (this.inChannel() ? this.community.send(text, mentions) : this.dm.send(text));
  }

  /** A new topic in the open forum (the chat bar answers in threads). */
  protected async postTopic(form: HTMLFormElement, subject: string, text: string): Promise<void> {
    if (!subject.trim() || !text.trim()) return;
    if (await this.community.postTopic(subject.trim(), text)) form.reset();
  }

  public sendFile(file: File): void {
    void (this.inChannel() ? this.community.sendFile(file) : this.dm.sendFile(file));
  }

  /** From a call note: joins that call of the open conversation. */
  public joinCall(message: Message): void {
    const room = this.dm.room();
    if (message.call && room.length) void this.voice.joinCall(room, message.call.id);
  }

  /** A channel message keeps the mentions whose text is still in it. */
  public edit({ id, text }: { id: string; text: string }): void {
    if (!this.inChannel()) {
      void this.dm.edit(id, text);
      return;
    }
    const before = this.community.messages().find((m) => m.id === id);
    const shown = this.messages().find((m) => m.id === id)?.mentions ?? [];
    const kept = (before?.mentions ?? []).filter((_, i) => text.includes(shown[i]));
    void this.community.edit(id, text, kept);
  }

  public remove(id: string): void {
    void (this.inChannel() ? this.community.remove(id) : this.dm.remove(id));
  }

  protected replyTo(id: string | null): void {
    if (this.inChannel()) this.community.replyingTo(id);
    else this.dm.replyingTo(id);
  }

  protected react({ id, emoji, on }: { id: string; emoji: string; on: boolean }): void {
    void (this.inChannel() ? this.community.react(id, emoji, on) : this.dm.react(id, emoji, on));
  }

  private message(
    id: string,
    sender: string,
    text: string,
    createdAt: number,
    attachment: Attachment | null,
  ): Message {
    return {
      id,
      senderId: sender,
      senderName: this.dm.label(sender),
      senderPicture: this.dm.peers()[sender]?.picture,
      mine: sender === this.user.user()?.pubkey,
      text,
      timestamp: new Date(createdAt * 1000),
      status: MessageStatus.SENT,
      attachment,
    };
  }
}
