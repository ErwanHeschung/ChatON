import { CdkMenu, CdkMenuItem, CdkMenuTrigger } from '@angular/cdk/menu';
import { ChangeDetectionStrategy, Component, signal } from '@angular/core';
import { Avatar } from '@components/avatar/avatar';
import { DateTime, nextHour } from '@components/date-time/date-time';
import { Select, SelectOption } from '@components/select/select';
import { LucideDynamicIcon, LucidePlus, LucideSettings, LucideTrash2 } from '@lucide/angular';

/** Every component of the design system on one page (development builds only: `/design`). */
@Component({
  selector: 'app-design-page',
  imports: [
    Avatar,
    CdkMenu,
    CdkMenuItem,
    CdkMenuTrigger,
    DateTime,
    LucideDynamicIcon,
    Select,
    SelectOption,
  ],
  templateUrl: './design.page.html',
  styleUrl: './design.page.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class DesignPage {
  protected readonly icons = { plus: LucidePlus, settings: LucideSettings, trash: LucideTrash2 };
  protected readonly length = signal('86400');
  protected readonly when = signal(nextHour());
  protected readonly names = ['Léa', 'Sam', 'Noa', 'Atelier Rust', 'Collectif Vélo', 'Erwan'];
}
