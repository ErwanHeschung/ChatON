import { ActiveDescendantKeyManager, Highlightable } from '@angular/cdk/a11y';
import { CdkConnectedOverlay, CdkOverlayOrigin, ConnectedPosition } from '@angular/cdk/overlay';
import {
  ChangeDetectionStrategy,
  Component,
  ElementRef,
  afterNextRender,
  contentChildren,
  forwardRef,
  inject,
  Injector,
  input,
  model,
  signal,
  viewChild,
} from '@angular/core';
import { LucideCheck, LucideChevronDown, LucideDynamicIcon } from '@lucide/angular';

let nextId = 0;

/** One choice of an `app-select`; its text is its label. */
@Component({
  selector: 'app-option',
  imports: [LucideDynamicIcon],
  template: `<span class="label"><ng-content /></span>
    @if (selected()) {
      <svg [lucideIcon]="check" size="16" aria-hidden="true"></svg>
    }`,
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: {
    role: 'option',
    '[id]': 'id',
    '[attr.aria-selected]': 'selected()',
    '[class.active]': 'active()',
    '(click)': 'select.pick(value())',
    '(pointerenter)': 'select.hover(this)',
  },
})
export class SelectOption implements Highlightable {
  readonly value = input.required<string>();
  protected readonly select = inject(forwardRef(() => Select));
  readonly element = inject<ElementRef<HTMLElement>>(ElementRef);
  readonly id = `app-option-${nextId++}`;
  protected readonly check = LucideCheck;
  protected readonly active = signal(false);
  protected selected = () => this.select.value() === this.value();

  label(): string {
    return this.element.nativeElement.textContent?.trim() ?? '';
  }
  getLabel = () => this.label();
  setActiveStyles(): void {
    this.active.set(true);
    this.element.nativeElement.scrollIntoView({ block: 'nearest' });
  }
  setInactiveStyles(): void {
    this.active.set(false);
  }
}

/**
 * A dropdown list, drawn by the app (never the system's). Options are projected:
 * `<app-select id="x" [(value)]="v"><app-option value="a">A</app-option></app-select>`.
 */
@Component({
  selector: 'app-select',
  imports: [CdkConnectedOverlay, CdkOverlayOrigin, LucideDynamicIcon],
  templateUrl: './select.html',
  changeDetection: ChangeDetectionStrategy.OnPush,
  // The id goes to the button, so a `<label for>` opens it.
  host: { '[attr.id]': 'null', '[attr.aria-label]': 'null' },
})
export class Select {
  readonly value = model('');
  readonly id = input(`app-select-${nextId++}`);
  readonly disabled = input(false);
  /** For a select without a visible `<label for>`. */
  readonly ariaLabel = input<string | null>(null, { alias: 'aria-label' });

  protected readonly options = contentChildren(SelectOption, { descendants: true });
  protected readonly open = signal(false);
  protected readonly chevron = LucideChevronDown;
  protected readonly positions: ConnectedPosition[] = [
    { originX: 'start', originY: 'bottom', overlayX: 'start', overlayY: 'top', offsetY: 4 },
    { originX: 'start', originY: 'top', overlayX: 'start', overlayY: 'bottom', offsetY: -4 },
  ];
  protected width = 0;

  private readonly trigger = viewChild.required<ElementRef<HTMLButtonElement>>('trigger');
  private readonly injector = inject(Injector);
  private keys: ActiveDescendantKeyManager<SelectOption> | null = null;

  protected current(): SelectOption | undefined {
    return this.options().find((o) => o.value() === this.value());
  }

  protected activeId(): string | null {
    return this.keys?.activeItem?.id ?? null;
  }

  protected toggle(): void {
    if (this.open()) this.close();
    else this.show();
  }

  private show(): void {
    if (this.disabled()) return;
    this.width = this.trigger().nativeElement.offsetWidth;
    this.keys = new ActiveDescendantKeyManager(this.options, this.injector)
      .withWrap()
      .withTypeAhead()
      .withHomeAndEnd();
    this.open.set(true);
    afterNextRender(
      () => {
        const current = this.current();
        if (current) this.keys?.setActiveItem(current);
        else this.keys?.setFirstItemActive();
      },
      { injector: this.injector },
    );
  }

  protected close(focus = true): void {
    if (!this.open()) return;
    this.open.set(false);
    this.keys?.destroy();
    this.keys = null;
    if (focus) this.trigger().nativeElement.focus();
  }

  pick(value: string): void {
    this.value.set(value);
    this.close();
  }

  hover(option: SelectOption): void {
    this.keys?.setActiveItem(option);
  }

  protected onKey(event: KeyboardEvent): void {
    if (!this.open()) {
      if (['ArrowDown', 'ArrowUp', 'Enter', ' '].includes(event.key)) {
        event.preventDefault();
        this.show();
      }
      return;
    }
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation(); // the dialog under it stays open
      this.close();
    } else if (event.key === 'Tab') {
      this.close(false);
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      const active = this.keys?.activeItem;
      if (active) this.pick(active.value());
    } else {
      this.keys?.onKeydown(event);
    }
  }
}
