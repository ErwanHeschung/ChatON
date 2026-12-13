import { Overlay, OverlayRef } from '@angular/cdk/overlay';
import { ComponentPortal } from '@angular/cdk/portal';
import { Directive, ElementRef, inject, Injectable, input } from '@angular/core';
import { Tooltip } from '@components/tooltip/tooltip';

type Side = 'top' | 'right';

/** The app's one tooltip: `appTooltip`, and every `title` attribute (see `listen`). */
@Injectable({ providedIn: 'root' })
export class Tooltips {
  private readonly overlay = inject(Overlay);
  private ref: OverlayRef | null = null;
  private host: Element | null = null;

  show(host: Element, text: string, side: Side = 'top'): void {
    if (this.host === host) return;
    this.hide();
    if (!text) return;
    this.host = host;
    const positionStrategy = this.overlay
      .position()
      .flexibleConnectedTo(host)
      .withPositions(
        side === 'right'
          ? [
              {
                originX: 'end',
                originY: 'center',
                overlayX: 'start',
                overlayY: 'center',
                offsetX: 12,
              },
            ]
          : [
              {
                originX: 'center',
                originY: 'top',
                overlayX: 'center',
                overlayY: 'bottom',
                offsetY: -8,
              },
              {
                originX: 'center',
                originY: 'bottom',
                overlayX: 'center',
                overlayY: 'top',
                offsetY: 8,
              },
            ],
      );
    this.ref = this.overlay.create({
      positionStrategy,
      scrollStrategy: this.overlay.scrollStrategies.close(),
      panelClass: 'tooltip-container',
    });
    this.ref.attach(new ComponentPortal(Tooltip)).instance.content.set(text);
  }

  hide(): void {
    this.ref?.dispose();
    this.ref = null;
    this.host = null;
  }

  /**
   * A `title` would open the system's tooltip: on hover, it moves to `data-tip` and shows as
   * ours. An icon-only control keeps it as its `aria-label`.
   */
  listen(): void {
    document.addEventListener('pointerover', (e) => {
      if (e.pointerType !== 'mouse') return;
      const el = (e.target as Element).closest('[title], [data-tip]');
      if (!el) return this.host && !this.host.contains(e.target as Node) ? this.hide() : undefined;
      const title = el.getAttribute('title');
      if (title !== null) {
        el.removeAttribute('title');
        el.setAttribute('data-tip', title);
        if (!el.hasAttribute('aria-label') && !el.textContent?.trim()) {
          el.setAttribute('aria-label', title);
        }
      }
      this.show(el, el.getAttribute('data-tip') ?? '');
    });
    document.addEventListener('pointerdown', () => this.hide());
    window.addEventListener('blur', () => this.hide());
  }
}

@Directive({
  selector: '[appTooltip]',
  host: {
    '(mouseenter)': 'show()',
    '(mouseleave)': 'tooltips.hide()',
    '(mousedown)': 'tooltips.hide()',
  },
})
export class TooltipDirective {
  text = input.required<string>({ alias: 'appTooltip' });
  /** `right` for vertical bars (the community rail). */
  side = input<Side>('top', { alias: 'appTooltipSide' });

  protected readonly tooltips = inject(Tooltips);
  private readonly elementRef = inject<ElementRef<Element>>(ElementRef);

  show() {
    this.tooltips.show(this.elementRef.nativeElement, this.text(), this.side());
  }
}
