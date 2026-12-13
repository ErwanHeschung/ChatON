import { ChangeDetectionStrategy, Component } from '@angular/core';

/** Pages before sign-in: the night, nothing else. */
@Component({
  selector: 'app-public-layout',
  templateUrl: './public.layout.html',
  styleUrl: './public.layout.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class PublicLayout {}
