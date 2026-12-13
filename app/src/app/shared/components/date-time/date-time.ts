import { CdkConnectedOverlay, CdkOverlayOrigin, ConnectedPosition } from '@angular/cdk/overlay';
import {
  ChangeDetectionStrategy,
  Component,
  computed,
  ElementRef,
  inject,
  input,
  LOCALE_ID,
  model,
  signal,
  viewChild,
} from '@angular/core';
import {
  LucideCalendar,
  LucideChevronLeft,
  LucideChevronRight,
  LucideDynamicIcon,
} from '@lucide/angular';
import { Select, SelectOption } from '@components/select/select';

const pad = (n: number) => String(n).padStart(2, '0');
/** The `datetime-local` format, so callers parse it like before: `2026-12-19T20:00`. */
const format = (d: Date) =>
  `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`;
const sameDay = (a: Date, b: Date) => a.toDateString() === b.toDateString();

let nextId = 0;

/** A date and time, picked in a calendar drawn by the app. Value: local `YYYY-MM-DDTHH:mm`, or ''. */
@Component({
  selector: 'app-date-time',
  imports: [CdkConnectedOverlay, CdkOverlayOrigin, LucideDynamicIcon, Select, SelectOption],
  templateUrl: './date-time.html',
  styleUrl: './date-time.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: { '[attr.id]': 'null' },
})
export class DateTime {
  readonly value = model('');
  readonly id = input(`app-date-time-${nextId++}`);
  /** Optional fields get a Clear button. */
  readonly clearable = input(false);

  private readonly locale = inject(LOCALE_ID);
  private readonly trigger = viewChild.required<ElementRef<HTMLButtonElement>>('trigger');
  protected readonly icons = {
    calendar: LucideCalendar,
    prev: LucideChevronLeft,
    next: LucideChevronRight,
  };
  protected readonly positions: ConnectedPosition[] = [
    { originX: 'start', originY: 'bottom', overlayX: 'start', overlayY: 'top', offsetY: 4 },
    { originX: 'start', originY: 'top', overlayX: 'start', overlayY: 'bottom', offsetY: -4 },
  ];
  protected readonly open = signal(false);

  protected readonly date = computed(() => (this.value() ? new Date(this.value()) : null));
  /** First day of the month on screen. */
  protected readonly month = signal(new Date());
  protected readonly today = new Date();

  protected readonly label = computed(() => {
    const d = this.date();
    return d
      ? new Intl.DateTimeFormat(this.locale, {
          weekday: 'short',
          day: 'numeric',
          month: 'short',
          hour: 'numeric',
          minute: '2-digit',
        }).format(d)
      : '';
  });
  protected readonly title = computed(() =>
    new Intl.DateTimeFormat(this.locale, { month: 'long', year: 'numeric' }).format(this.month()),
  );

  /** Sunday first in English (US), Monday elsewhere. */
  private readonly firstDay = this.locale === 'en' || this.locale === 'en-US' ? 0 : 1;
  protected readonly weekdays = Array.from({ length: 7 }, (_, i) =>
    new Intl.DateTimeFormat(this.locale, { weekday: 'narrow' }).format(
      new Date(2024, 0, 7 + this.firstDay + i), // 2024-01-07 was a Sunday
    ),
  );
  /** Six weeks, from the week of the 1st. */
  protected readonly days = computed(() => {
    const first = this.month();
    const start = new Date(first.getFullYear(), first.getMonth(), 1);
    start.setDate(1 - ((start.getDay() - this.firstDay + 7) % 7));
    return Array.from(
      { length: 42 },
      (_, i) => new Date(start.getFullYear(), start.getMonth(), start.getDate() + i),
    );
  });

  protected readonly hours = Array.from({ length: 24 }, (_, h) => ({
    value: String(h),
    label: new Intl.DateTimeFormat(this.locale, { hour: 'numeric' }).format(
      new Date(2024, 0, 1, h),
    ),
  }));
  protected readonly minutes = Array.from({ length: 12 }, (_, i) => String(i * 5));

  protected readonly pad = pad;
  protected readonly sameDay = sameDay;
  protected width = 0;

  protected toggle(): void {
    if (this.open()) return this.close();
    const d = this.date() ?? new Date();
    this.month.set(new Date(d.getFullYear(), d.getMonth(), 1));
    this.width = this.trigger().nativeElement.offsetWidth;
    this.open.set(true);
  }

  protected close(focus = true): void {
    if (!this.open()) return;
    this.open.set(false);
    if (focus) this.trigger().nativeElement.focus();
  }

  protected shift(months: number): void {
    const m = this.month();
    this.month.set(new Date(m.getFullYear(), m.getMonth() + months, 1));
  }

  /** A day keeps the time already set, 20:00 at first. */
  protected pickDay(day: Date): void {
    const time = this.date();
    const d = new Date(day);
    d.setHours(time?.getHours() ?? 20, time?.getMinutes() ?? 0);
    this.value.set(format(d));
    if (day.getMonth() !== this.month().getMonth()) this.shift(day < this.month() ? -1 : 1);
  }

  protected setTime(hours: number | null, minutes: number | null): void {
    const d = this.date() ?? new Date(new Date().setHours(20, 0, 0, 0));
    d.setHours(hours ?? d.getHours(), minutes ?? d.getMinutes());
    this.value.set(format(d));
  }

  protected clear(): void {
    this.value.set('');
    this.close();
  }

  protected onKey(event: KeyboardEvent): void {
    if (event.key === 'Escape' && this.open()) {
      event.preventDefault();
      event.stopPropagation(); // the dialog under it stays open
      this.close();
    }
  }
}

/** The next whole hour, as a `DateTime` value. */
export const nextHour = () => {
  const d = new Date();
  d.setHours(d.getHours() + 1, 0, 0, 0);
  return format(d);
};
