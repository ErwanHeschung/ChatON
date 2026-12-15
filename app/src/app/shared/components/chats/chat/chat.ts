import {
  afterRenderEffect,
  ChangeDetectionStrategy,
  Component,
  computed,
  ElementRef,
  inject,
  input,
  output,
  untracked,
} from '@angular/core';
import { DatePipe, NgOptimizedImage } from '@angular/common';
import { LucideDynamicIcon, LucideHash, LucideUsers, LucideX } from '@lucide/angular';
import { Avatar } from '@components/avatar/avatar';
import { ChatBar } from '@components/chats/chat-bar/chat-bar';
import { ChatBubble } from '@components/chats/chat-bubble/chat-bubble';
import { MentionCandidate, Message } from '@models/Message.model';
import { ShellService } from '@services/shell.service';
import { TypingStore } from '@stores/typing.store';
import { CommunityStore } from '@stores/community.store';

/** A run of messages by one author stays grouped if each follows the previous within this. */
const GROUP_GAP_MS = 7 * 60 * 1000;

const sameDay = (a: Date, b: Date) => a.toDateString() === b.toDateString();

/** "today", "yesterday", or the date itself, for the separator above a day's first message. */
function dayLabel(date: Date): 'today' | 'yesterday' | Date {
  const yesterday = new Date();
  yesterday.setDate(yesterday.getDate() - 1);
  if (sameDay(date, new Date())) return 'today';
  if (sameDay(date, yesterday)) return 'yesterday';
  return date;
}

@Component({
  selector: 'app-chat',
  imports: [ChatBubble, ChatBar, Avatar, DatePipe, LucideDynamicIcon, NgOptimizedImage],
  templateUrl: './chat.html',
  styleUrl: './chat.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class Chat {
  protected readonly shell = inject(ShellService);
  protected readonly community = inject(CommunityStore);
  protected readonly typingStore = inject(TypingStore);
  private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
  protected readonly icons = { group: LucideUsers, close: LucideX, hash: LucideHash };
  /** Newest first: the list is rendered bottom-up (`column-reverse`). */
  public readonly messages = input<Message[]>([]);
  public readonly disabled = input(false);
  public readonly error = input<string | null>(null);
  public readonly send = output<{ text: string; mentions: string[] }>();
  /** Who `@` may mention (channels). */
  public readonly candidates = input<MentionCandidate[]>([]);
  public readonly file = output<File>();
  /** My message `id` now reads `text`. */
  public readonly edit = output<{ id: string; text: string }>();
  /** Id of a message to delete. */
  public readonly remove = output<string>();
  /** Join the call a note announces (its message). */
  public readonly join = output<Message>();
  /** Whom the next message answers (their name), if any. */
  public readonly replying = input<string | null>(null);
  /** Answer a message (its id); null: not anymore. */
  public readonly reply = output<string | null>();
  public readonly react = output<{ id: string; emoji: string; on: boolean }>();
  public readonly pin = output<{ id: string; pinned: boolean }>();
  /** Open the thread of this message (its id). */
  public readonly thread = output<string>();

  /** Each message, whether it continues its author's run, and the day it opens (if any). */
  protected readonly rows = computed(() => {
    const messages = this.messages();
    return messages.map((message, i) => {
      const older = messages[i + 1];
      const newDay = !older || !sameDay(older.timestamp, message.timestamp);
      const continued =
        !!older &&
        !newDay &&
        older.senderId === message.senderId &&
        !older.subject &&
        !message.subject &&
        older.timer == null &&
        message.timer == null &&
        !older.call &&
        !message.call &&
        !message.reply &&
        !message.pinned &&
        message.timestamp.getTime() - older.timestamp.getTime() < GROUP_GAP_MS;
      return { message, continued, day: newDay ? dayLabel(message.timestamp) : null };
    });
  });

  constructor() {
    // Bring the asked message into view once it's rendered, and flash it.
    afterRenderEffect(() => {
      const id = this.shell.focus();
      this.rows();
      const bubble =
        id && this.host.nativeElement.querySelector(`[data-message="${CSS.escape(id)}"]`);
      if (!bubble) return;
      bubble.scrollIntoView({ block: 'center' });
      bubble.classList.remove('located');
      void (bubble as HTMLElement).offsetWidth; // restarts the glow on a second jump
      bubble.classList.add('located');
      untracked(() => this.shell.focus.set(null));
    });
  }
}
