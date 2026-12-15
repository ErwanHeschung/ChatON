import { Poll } from '@models/Community.model';
import { CommunityStore } from '@stores/community.store';
import { ShellService } from '@services/shell.service';
import { ModalService } from '@services/modal.service';
import { ReportDialog } from '@components/chats/report-dialog/report-dialog';
import { timerLabel } from '@stores/dm.store';
import {
  afterNextRender,
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  ElementRef,
  inject,
  Injector,
  input,
  output,
  signal,
  viewChild,
} from '@angular/core';
import { AsyncPipe, DatePipe } from '@angular/common';
import {
  LucideDownload,
  LucideFlag,
  LucideCheckCheck,
  LucideDynamicIcon,
  LucideFile,
  LucidePencil,
  LucidePhone,
  LucidePhoneOff,
  LucidePin,
  LucidePinOff,
  LucideCalendarDays,
  LucideMessagesSquare,
  LucideReply,
  LucideSmilePlus,
  LucideTrash2,
} from '@lucide/angular';
import { CdkConnectedOverlay, ConnectedPosition, OverlayModule } from '@angular/cdk/overlay';
import { EmojiSelect } from '@components/chats/emoji-select/emoji-select';
import { Avatar, identityHue } from '@components/avatar/avatar';
import { Attachment } from '@models/Media.model';
import { Message } from '@models/Message.model';
import { MediaService } from '@services/media.service';
import { emojiSize, EmojiTextPipe } from '@pipes/emoji-text.pipe';
import { markdown, Run } from '@pipes/markdown';
import { invoke } from '@tauri-apps/api/core';
import { ProfileDirective } from '@directives/profile';
import { AudioPlayer } from '@components/chats/audio-player/audio-player';

@Component({
  selector: 'app-chat-bubble',
  imports: [
    AudioPlayer,
    Avatar,
    AsyncPipe,
    DatePipe,
    EmojiSelect,
    LucideDynamicIcon,
    EmojiTextPipe,
    OverlayModule,
    ProfileDirective,
  ],
  templateUrl: './chat-bubble.html',
  styleUrl: './chat-bubble.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: {
    '[attr.data-message]': 'message().id',
    '[class.continued]': 'continued()',
    '[class.mentioned]': 'message().mentionsMe',
    '[class.mine]': 'message().mine',
    '[class.fresh]': 'fresh()',
    '[style.--hue]': 'hue()',
    '(mouseleave)': 'confirming.set(false)',
  },
})
export class ChatBubble {
  protected readonly hue = computed(() => identityHue(this.message().senderId));
  protected readonly hueOf = identityHue;
  /** Sent or received a moment ago, not history: it gets an entrance. */
  protected readonly fresh = computed(
    () => Date.now() - this.message().timestamp.getTime() < 10_000,
  );
  protected readonly media = inject(MediaService);
  private readonly modal = inject(ModalService);
  protected readonly shell = inject(ShellService);

  /** Someone else's channel message: to the moderators (spec § 9, Modération). */
  protected report(): void {
    this.community.startReport(this.message().id);
    this.modal.open(ReportDialog);
  }
  protected pollEnded(poll: Poll): boolean {
    return !!poll.ends_at && poll.ends_at * 1000 < Date.now();
  }

  /** One choice: picks it, or takes it back. Several: toggles it. */
  protected vote(poll: Poll, id: string): void {
    const has = poll.mine.includes(id);
    const choices = poll.multiple
      ? has
        ? poll.mine.filter((c) => c !== id)
        : [...poll.mine, id]
      : has
        ? []
        : [id];
    void this.community.vote(this.message().id, choices);
  }

  /** Its emoji, in a channel (spec § 9, Emojis de la communauté). */
  protected readonly community = inject(CommunityStore);
  public message = input.required<Message>();
  /** Same author as the message above, shortly after: no avatar or name. */
  public readonly continued = input(false);
  public readonly remove = output<void>();
  /** My message now reads this. */
  public readonly edit = output<string>();
  /** Its text is in a field, being changed. */
  protected readonly editing = signal(false);
  private readonly field = viewChild<ElementRef<HTMLTextAreaElement>>('field');

  constructor() {
    // The field opens focused, the caret at the end.
    effect(() => {
      const field = this.field()?.nativeElement;
      field?.focus();
      field?.setSelectionRange(field.value.length, field.value.length);
    });
  }
  /** Join the call this note announces. */
  public readonly join = output<void>();
  /** Answer this message. */
  public readonly reply = output<void>();
  /** Add (`on`) or take back my emoji. */
  public readonly react = output<{ emoji: string; on: boolean }>();
  /** Open its thread (start one, if it has none). */
  public readonly thread = output<void>();
  /** Pin (true) or unpin. */
  public readonly pin = output<boolean>();
  /** The emoji picker of the toolbar is open: the toolbar stays. */
  protected readonly picking = signal(false);
  /** Under the button, else above it. */
  protected readonly pickerAt: ConnectedPosition[] = [
    { originX: 'end', originY: 'bottom', overlayX: 'end', overlayY: 'top', offsetY: 4 },
    { originX: 'end', originY: 'top', overlayX: 'end', overlayY: 'bottom', offsetY: -4 },
  ];
  private readonly injector = inject(Injector);
  /** Placed again once drawn: measured empty, it would "fit" anywhere and run off the window. */
  protected settle(picker: CdkConnectedOverlay): void {
    afterNextRender(() => picker.overlayRef.updatePosition(), { injector: this.injector });
  }
  protected readonly pinnedLabel = $localize`:@@chat.pinned:Pinned`;
  protected readonly pinTitle = $localize`:@@chat.pin:Pin`;
  protected readonly unpinTitle = $localize`:@@chat.unpin:Unpin`;
  /** First click asks, second deletes. */
  public readonly confirming = signal(false);
  public readonly saveFailed = signal(false);
  protected readonly timerLabel = timerLabel;
  protected readonly icons = {
    file: LucideFile,
    delete: LucideTrash2,
    save: LucideDownload,
    call: LucidePhone,
    callEnded: LucidePhoneOff,
    reply: LucideReply,
    react: LucideSmilePlus,
    pin: LucidePin,
    unpin: LucidePinOff,
    edit: LucidePencil,
    thread: LucideMessagesSquare,
    calendar: LucideCalendarDays,
    report: LucideFlag,
    seen: LucideCheckCheck,
  };

  /** Enter saves (a changed, non-empty text), Escape gives up; Shift+Enter is a new line. */
  protected editKey(event: KeyboardEvent, field: HTMLTextAreaElement): void {
    if (event.key === 'Escape') {
      this.editing.set(false);
    } else if (event.key === 'Enter' && !event.shiftKey) {
      event.preventDefault();
      const text = field.value.trim();
      if (text && text !== this.message().text) this.edit.emit(text);
      this.editing.set(false);
    }
  }

  /** From the picker: one emoji, then it closes. Already mine: nothing to add. */
  protected pickReaction(emoji: string): void {
    this.picking.set(false);
    if (!this.message().reactions?.some((r) => r.emoji === emoji && r.mine)) {
      this.react.emit({ emoji, on: true });
    }
  }
  protected readonly big = computed(() => emojiSize(this.message().text, this.community.emoji()));

  /** Markdown blocks; each run of text cut around its mentions, which show as chips. */
  protected readonly blocks = computed(() => {
    const { text, mentions = [] } = this.message();
    const escaped = [...mentions]
      .sort((a, b) => b.length - a.length)
      .map((m) => m.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'));
    const around = escaped.length ? new RegExp(`(${escaped.join('|')})`) : null;
    const parts = (run: Run) =>
      around && !run.code && !run.href
        ? run.text
            .split(around)
            .filter(Boolean)
            .map((part) => ({ text: part, mention: mentions.includes(part) }))
        : [{ text: run.text, mention: false }];
    return markdown(text).map((block) => ({
      kind: block.kind,
      runs: block.runs.map((run) => ({ ...run, parts: parts(run) })),
    }));
  });
  protected readonly spoilerLabel = $localize`:@@chat.spoiler:Spoiler, press to show`;
  /** Spoilers clicked open (`block-run`). */
  protected readonly revealed = signal(new Set<string>());

  protected reveal(id: string): void {
    this.revealed.update((open) => new Set(open).add(id));
  }

  protected host(url: string): string {
    return URL.canParse(url) ? new URL(url).host : url;
  }

  /** In the system browser, through core (http and https only), never in the app. */
  protected openLink(event: MouseEvent, url: string): void {
    event.preventDefault();
    invoke('open_link', { url }).catch(() => undefined);
  }
  /** Opens the lightbox, the image growing out of its thumbnail (Web Animations, motion tokens). */
  protected enlarge(dialog: HTMLDialogElement, thumb: HTMLElement): void {
    dialog.showModal();
    const img = dialog.querySelector('img');
    const to = img?.getBoundingClientRect();
    if (!img || !to?.width || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    const from = thumb.getBoundingClientRect();
    const css = getComputedStyle(img);
    img.animate(
      [
        {
          transformOrigin: 'top left',
          transform: `translate(${from.left - to.left}px, ${from.top - to.top}px) scale(${from.width / to.width}, ${from.height / to.height})`,
        },
        { transformOrigin: 'top left', transform: 'none' },
      ],
      {
        duration: parseFloat(css.getPropertyValue('--duration-slow')) || 320,
        easing: css.getPropertyValue('--ease-out').trim() || 'ease-out',
      },
    );
  }

  /** The time today, the day and time before. */
  public isImage(file: Attachment): boolean {
    return file.mime.startsWith('image/');
  }

  public isAudio(file: Attachment): boolean {
    return file.mime.startsWith('audio/');
  }

  public size(bytes: number): string {
    return bytes < 1024 * 1024
      ? `${Math.max(1, Math.round(bytes / 1024))} KB`
      : `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  }

  public save(file: Attachment): void {
    this.saveFailed.set(false);
    this.media.save(file).catch(() => this.saveFailed.set(true));
  }
}
