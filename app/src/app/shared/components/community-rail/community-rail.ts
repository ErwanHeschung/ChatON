import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  OnInit,
  signal,
} from '@angular/core';
import { NgOptimizedImage } from '@angular/common';
import { NavigationEnd, Router } from '@angular/router';
import {
  LucideBell,
  LucideCircleUser,
  LucideDynamicIcon,
  LucideGlobe,
  LucideLayoutGrid,
  LucideMessageCircle,
  LucidePlus,
} from '@lucide/angular';
import { filter } from 'rxjs';
import { ROUTES } from '@app/app.routes';
import { Avatar } from '@components/avatar/avatar';
import { CommunityDialog } from '@components/servers/community-dialog/community-dialog';
import { TooltipDirective } from '@directives/tooltip';
import { ModalService } from '@services/modal.service';
import { ShellService } from '@services/shell.service';
import { CommunityStore } from '@stores/community.store';
import { DmStore } from '@stores/dm.store';
import { Community } from '@models/Community.model';

type Section = 'activity' | 'dms' | 'servers';

/**
 * The app's navigation: Activity, private messages, the network, then my communities.
 * Labels from 1280px, icons below; on phones, tabs at the bottom and a strip of communities.
 */
@Component({
  selector: 'app-community-rail',
  imports: [Avatar, LucideDynamicIcon, NgOptimizedImage, TooltipDirective],
  templateUrl: './community-rail.html',
  styleUrl: './community-rail.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
  host: { '[class]': 'section()', '[class.chat-open]': 'shell.chatOpen()' },
})
export class CommunityRail implements OnInit {
  protected readonly store = inject(CommunityStore);
  protected readonly dm = inject(DmStore);
  private readonly router = inject(Router);
  private readonly modal = inject(ModalService);
  protected readonly shell = inject(ShellService);
  protected readonly icons = {
    activity: LucideBell,
    dms: LucideMessageCircle,
    network: LucideGlobe,
    communities: LucideLayoutGrid,
    me: LucideCircleUser,
    add: LucidePlus,
  };
  protected readonly labels = {
    activity: $localize`:@@activity.title:Activity`,
    dms: $localize`:@@shell.dms:Private messages`,
    tabDms: $localize`:@@shell.tab-dms:Messages`,
    network: $localize`:@@network.title:Network`,
    communities: $localize`:@@shell.communities:Communities`,
    me: $localize`:@@shell.me:Me`,
    add: $localize`:@@community.add:Create or join a community`,
  };

  protected readonly section = signal<Section>('activity');
  /** Labels are shown: no tooltips needed. */

  /** Mentions of me, and conversations with something new: what Activity holds. */
  protected readonly activityCount = computed(
    () =>
      this.store.communities().reduce((n, c) => n + this.mentionsIn(c), 0) +
      this.dm.unreadChats().length,
  );

  ngOnInit(): void {
    const update = () => {
      const url = this.router.url;
      this.section.set(
        url.includes(`/${ROUTES.DMS}`)
          ? 'dms'
          : url.includes(`/${ROUTES.SERVERS}`)
            ? 'servers'
            : 'activity',
      );
    };
    update();
    this.router.events.pipe(filter((e) => e instanceof NavigationEnd)).subscribe(update);
    this.store.load().catch(() => undefined);
    this.dm.load().catch(() => undefined);
  }

  public go(section: Section): void {
    this.shell.network.set(false);
    void this.router.navigate([
      ROUTES.CHAT,
      { activity: ROUTES.ACTIVITY, dms: ROUTES.DMS, servers: ROUTES.SERVERS }[section],
    ]);
  }

  /** The map takes the sheet (on phones, the screen) until something else is opened. */
  public toggleNetwork(): void {
    this.shell.network.update((open) => !open);
    if (this.shell.network()) this.shell.chatOpen.set(true);
  }

  public open(id: string): void {
    this.shell.network.set(false);
    void this.store.select(id);
    if (this.section() !== 'servers') {
      void this.router.navigate([ROUTES.CHAT, ROUTES.SERVERS]);
    }
  }

  /** A channel of it has something new from someone else. */
  protected unread(community: Community): boolean {
    return community.channels.some((c) => c.unread);
  }

  protected mentionsIn(community: Community): number {
    return community.channels.reduce((n, c) => n + c.mentions, 0);
  }

  public add(): void {
    this.modal.open(CommunityDialog);
  }
}
