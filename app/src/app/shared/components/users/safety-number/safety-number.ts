import {
  ChangeDetectionStrategy,
  Component,
  computed,
  effect,
  inject,
  input,
  signal,
} from '@angular/core';
import { LucideDynamicIcon, LucideShieldCheck } from '@lucide/angular';
import { DmStore } from '@stores/dm.store';

/** Our safety number with `pubkey`, to compare in person, and marking them verified (spec § 14). */
@Component({
  selector: 'app-safety-number',
  imports: [LucideDynamicIcon],
  template: `
    <div class="row">
      @if (verified()) {
        <span class="badge badge-accent">
          <svg [lucideIcon]="verifiedIcon" size="12"></svg>
          <ng-container i18n="@@safety.verified">Verified</ng-container>
        </span>
      }
      @if (!groups().length) {
        <button type="button" class="btn btn-ghost btn-sm" (click)="show()" i18n="@@safety.show">
          Safety number
        </button>
      } @else if (verified()) {
        <button
          type="button"
          class="btn btn-ghost btn-sm"
          (click)="dm.setVerified(pubkey(), false)"
          i18n="@@safety.unmark"
        >
          Unmark as verified
        </button>
      } @else {
        <button
          type="button"
          class="btn btn-sm"
          (click)="dm.setVerified(pubkey(), true)"
          i18n="@@safety.mark"
        >
          Mark as verified
        </button>
      }
    </div>
    @if (groups().length) {
      <p class="number" i18n-aria-label="@@safety.label" aria-label="Safety number">
        @for (group of groups(); track $index) {
          <span>{{ group }}</span>
        }
      </p>
      <p class="hint" i18n="@@safety.hint">
        Compare it with theirs, in person or on a call. The same digits: you talk to the right
        person.
      </p>
    }
  `,
  styles: `
    :host {
      display: block;
      width: 100%;
    }

    .row {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: var(--space-2);

      .badge {
        gap: var(--space-1);
      }
    }

    .number {
      display: grid;
      grid-template-columns: repeat(4, auto);
      justify-content: start;
      gap: var(--space-1) var(--space-3);
      margin: var(--space-2) 0 0;
      color: var(--content-primary);
      font-family: var(--font-mono);
      font-size: var(--text-sm);
      font-variant-numeric: tabular-nums;
    }

    .hint {
      margin: var(--space-2) 0 0;
      color: var(--content-secondary);
      font-size: var(--text-xs);
    }
  `,
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SafetyNumber {
  protected readonly dm = inject(DmStore);
  public readonly pubkey = input.required<string>();

  protected readonly verifiedIcon = LucideShieldCheck;
  protected readonly verified = computed(() => this.dm.peers()[this.pubkey()]?.verified ?? false);
  private readonly number = signal<string | null>(null);
  protected readonly groups = computed(() => this.number()?.split(' ') ?? []);

  constructor() {
    // Another person: hide the number until asked again.
    effect(() => {
      this.pubkey();
      this.number.set(null);
    });
  }

  protected async show(): Promise<void> {
    this.number.set(await this.dm.safetyNumber(this.pubkey()));
  }
}
