import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  input,
  output,
  signal,
} from '@angular/core';
import {
  LucideAtSign,
  LucideCalendarPlus,
  LucideChartBar,
  LucideDynamicIcon,
  LucideImagePlay,
  LucidePaperclip,
  LucideSmile,
} from '@lucide/angular';
import { PollDialog } from '@components/chats/poll-dialog/poll-dialog';
import { EventDialog } from '@components/chats/event-dialog/event-dialog';
import { ModalService } from '@services/modal.service';
import { CommunityStore } from '@stores/community.store';
import { Avatar } from '@components/avatar/avatar';
import { MentionCandidate } from '@models/Message.model';
import { EmojiSelect } from '@components/chats/emoji-select/emoji-select';
import { ConnectedPosition, OverlayModule } from '@angular/cdk/overlay';
import { VoiceRecorder } from '@components/chats/voice-recorder/voice-recorder';
import { GifSelect } from '@components/chats/gif-select/gif-select';
import { invoke } from '@tauri-apps/api/core';

@Component({
  selector: 'app-chat-bar',
  imports: [Avatar, LucideDynamicIcon, EmojiSelect, GifSelect, OverlayModule, VoiceRecorder],
  templateUrl: './chat-bar.html',
  styleUrl: './chat-bar.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ChatBar {
  public readonly emojiIcon = LucideSmile;
  public isPickerOpen = false;
  protected readonly gifIcon = LucideImagePlay;
  protected readonly gifOpen = signal(false);
  /** My instance's GIF provider; none: no button (spec/federation.md § 3, GIF). */
  protected readonly gifProvider = signal<string | null>(null);
  public readonly attachIcon = LucidePaperclip;
  protected readonly pollIcon = LucideChartBar;
  protected readonly eventIcon = LucideCalendarPlus;
  private readonly modal = inject(ModalService);

  constructor() {
    invoke<string | null>('gif_provider').then(
      (p) => this.gifProvider.set(p),
      () => undefined,
    );
  }

  protected sendGif(file: File): void {
    this.gifOpen.set(false);
    this.file.emit(file);
  }

  /** A poll, in a channel (spec § 9, Sondage). */
  protected poll(): void {
    this.modal.open(PollDialog);
  }

  /** An event, in a channel (spec § 9, Événement). */
  protected event(): void {
    this.modal.open(EventDialog);
  }
  /** A key changed the text: I'm typing. */
  public readonly typing = output<void>();
  /** What's open, for the placeholder: "Message #général", "Message @lea@chaton.fr". */
  public readonly target = input('');
  public readonly channel = input(false);
  private readonly community = inject(CommunityStore);
  protected readonly placeholder = computed(() =>
    this.channel()
      ? this.community.thread()
        ? $localize`:@@chat.message-to-thread:Reply in the thread`
        : $localize`:@@chat.message-to-channel:Message #${this.target()}:name:`
      : $localize`:@@chat.message-to:Message ${this.target()}:name:`,
  );
  /** Above the button, right-aligned with it. */
  protected readonly pickerPositions: ConnectedPosition[] = [
    { originX: 'end', originY: 'top', overlayX: 'end', overlayY: 'bottom', offsetY: -8 },
  ];
  public readonly send = output<{ text: string; mentions: string[] }>();
  /** Who `@` may mention here (channels; none in DMs). */
  public readonly candidates = input<MentionCandidate[]>([]);
  protected readonly atIcon = LucideAtSign;
  /** What follows the `@` before the caret; null: not mentioning. */
  protected readonly query = signal<string | null>(null);
  protected readonly active = signal(0);
  protected readonly matches = computed(() => {
    const q = this.query()?.toLowerCase();
    if (q === undefined) return [];
    return this.candidates()
      .filter((c) => c.text.toLowerCase().includes(q) || c.name.toLowerCase().includes(q))
      .slice(0, 8);
  });
  /** Mentions picked, by their text: kept if the text is still there when sent. */
  private readonly picked = new Map<string, string>();

  /** As tall as its lines, up to its max-height (no `field-sizing` in WebKitGTK). */
  protected grow(text: HTMLTextAreaElement): void {
    text.style.height = 'auto';
    text.style.height = `${text.scrollHeight}px`;
  }

  protected typed(input: HTMLTextAreaElement): void {
    const before = input.value.slice(0, input.selectionStart ?? input.value.length);
    this.query.set(/(?:^|\s)@(\S*)$/.exec(before)?.[1] ?? null);
    this.active.set(0);
  }

  protected key(event: KeyboardEvent, input: HTMLTextAreaElement): void {
    const n = this.matches().length;
    if (n && (event.key === 'ArrowDown' || event.key === 'ArrowUp')) {
      event.preventDefault();
      this.active.update((i) => (i + (event.key === 'ArrowDown' ? 1 : n - 1)) % n);
    } else if (n && (event.key === 'Enter' || event.key === 'Tab')) {
      event.preventDefault();
      this.choose(input, this.matches()[this.active()]);
    } else if (n && event.key === 'Escape') {
      this.query.set(null);
    } else if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
      // Enter sends, Shift+Enter starts a new line.
      event.preventDefault();
      this.submit(input);
    }
  }

  /** Replaces the `@…` being typed by the candidate's text. */
  protected choose(input: HTMLTextAreaElement, c: MentionCandidate): void {
    const caret = input.selectionStart ?? input.value.length;
    const start = input.value.lastIndexOf('@', caret - 1);
    input.setRangeText(`${c.text} `, start, caret, 'end');
    this.picked.set(c.text, c.id);
    this.query.set(null);
  }
  public readonly file = output<File>();

  public pick(input: HTMLInputElement): void {
    const file = input.files?.[0];
    input.value = '';
    if (file) {
      this.file.emit(file);
    }
  }

  /** A pasted image (or file) is sent like a picked one. */
  public paste(event: ClipboardEvent): void {
    const file = event.clipboardData?.files[0];
    if (file) {
      event.preventDefault();
      this.file.emit(file);
    }
  }

  /** At the caret (replacing a selection); the picker stays open for more. */
  public insert(input: HTMLTextAreaElement, emoji: string): void {
    const end = input.value.length;
    input.setRangeText(emoji, input.selectionStart ?? end, input.selectionEnd ?? end, 'end');
    this.grow(input);
  }

  public submit(input: HTMLTextAreaElement): void {
    const text = input.value;
    if (text.trim()) {
      const mentions = [...this.picked].filter(([t]) => text.includes(t)).map(([, id]) => id);
      this.send.emit({ text, mentions });
      input.value = '';
      this.grow(input);
      this.picked.clear();
    }
  }
}
