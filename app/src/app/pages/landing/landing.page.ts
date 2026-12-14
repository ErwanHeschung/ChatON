import { NgOptimizedImage } from '@angular/common';
import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  inject,
  signal,
} from '@angular/core';
import { LinkJoin } from '@components/auth/link-join/link-join';
import { Login } from '@components/auth/login/login';
import { Register } from '@components/auth/register/register';
import { LanguageToggle } from '@components/language-toggle/language-toggle';
import { arc, baseImage, project } from '@components/network/projection';
import { PublicLayout } from '@layouts/public/public.layout';
import { ModalService } from '@services/modal.service';

type World = typeof import('@components/network/world');

/**
 * Made-up instances for the map, each where its admin could live: a ring around the pitch,
 * none behind it (West and Central Africa, the Middle East).
 */
const PLACES: [string, string][] = [
  ['volcan.example', 'MX'],
  ['baie.example', 'US'],
  ['plage.example', 'BR'],
  ['pampa.example', 'AR'],
  ['fjord.example', 'SE'],
  ['cap.example', 'ZA'],
  ['epices.example', 'IN'],
  ['port.example', 'SG'],
  ['ramen.example', 'JP'],
  ['corail.example', 'AU'],
  ['nord.example', 'CA'],
];
/** Who talks to whom, by index in PLACES: no centre, every one a peer. */
const ROUTES = [
  [10, 1],
  [1, 0],
  [0, 2],
  [2, 3],
  [3, 5],
  [2, 5],
  [5, 9],
  [5, 6],
  [6, 7],
  [7, 9],
  [7, 8],
  [8, 1],
  [4, 10],
  [4, 6],
];

@Component({
  selector: 'app-landing-page',
  imports: [NgOptimizedImage, LanguageToggle, PublicLayout],
  templateUrl: './landing.page.html',
  // The Network tab's map, fireflies and comets, as the backdrop.
  styleUrls: ['../../shared/components/network/map.scss', './landing.page.scss'],
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class LandingPage {
  private readonly modalService = inject(ModalService);

  /** The map data, in its own chunk, as the Network tab loads it. */
  protected readonly world = signal<World | null>(null);
  protected readonly base = computed(() => {
    const world = this.world();
    return world ? baseImage(world, new Date()) : null;
  });
  protected readonly markers = computed(() => {
    const world = this.world();
    if (!world) return [];
    return PLACES.map(([domain, country]) => {
      const [x, y] = project(...world.COUNTRIES[country]);
      return { domain, x, y };
    });
  });
  protected readonly routes = computed(() => {
    const m = this.markers();
    return m.length ? ROUTES.map(([a, b]) => arc([m[a].x, m[a].y], [m[b].x, m[b].y])) : [];
  });
  /** The instance whose name shows; each in turn. */
  protected readonly lit = signal(0);

  constructor() {
    void import('@components/network/world').then((w) => this.world.set(w));
    const tick = setInterval(() => this.lit.update((k) => (k + 1) % PLACES.length), 2400);
    inject(DestroyRef).onDestroy(() => clearInterval(tick));
  }

  public openLogin(): void {
    this.modalService.open(Login);
  }

  public openLinkJoin(): void {
    this.modalService.open(LinkJoin);
  }

  public openRegister(): void {
    this.modalService.open(Register);
  }
}
