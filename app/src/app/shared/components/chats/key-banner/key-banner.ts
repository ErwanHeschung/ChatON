import { ChangeDetectionStrategy, Component, computed, inject, input } from '@angular/core';
import { LucideDynamicIcon, LucideShieldAlert } from '@lucide/angular';
import { SafetyNumber } from '@components/users/safety-number/safety-number';
import { DmStore } from '@stores/dm.store';

/** Above the composer: `pubkey`'s handle used to lead to another key (spec § 14). */
@Component({
  selector: 'app-key-banner',
  imports: [LucideDynamicIcon, SafetyNumber],
  template: `
    <svg class="icon" [lucideIcon]="icon" size="20"></svg>
    <p class="text">
      <strong
        >{{ name() }}</strong
      >&ngsp;<ng-container i18n="@@key-changed.text"
        >has a new key. It may not be the same person: compare your safety numbers before
        writing.</ng-container
      >
    </p>
    <div class="actions">
      <button
        type="button"
        class="btn btn-ghost btn-sm"
        (click)="dm.acceptKey(pubkey())"
        i18n="@@key-changed.accept"
      >
        Accept the new key
      </button>
    </div>
    <app-safety-number [pubkey]="pubkey()" />
  `,
  styleUrl: '../request-banner/request-banner.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class KeyBanner {
  protected readonly dm = inject(DmStore);
  public readonly pubkey = input.required<string>();

  protected readonly icon = LucideShieldAlert;
  protected readonly name = computed(() => this.dm.label(this.pubkey()));
}
