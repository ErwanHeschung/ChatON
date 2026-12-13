import { ChangeDetectionStrategy, Component, inject, isDevMode } from '@angular/core';
import { Tooltips } from '@directives/tooltip';
import { RouterOutlet } from '@angular/router';
import { ModalService } from './shared/services/modal-service';
import { Modal } from './shared/components/modal/modal';
import { Titlebar } from './shared/components/titlebar/titlebar';
import { isTauri } from '@tauri-apps/api/core';
import { ThemeService } from '@services/theme.service';

@Component({
  selector: 'app-root',
  imports: [RouterOutlet, Modal, Titlebar],
  templateUrl: './app.html',
  styleUrl: './app.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class App {
  public readonly modalService: ModalService = inject(ModalService);
  /** Desktop window: native decorations are off, the app draws its own controls. */
  protected readonly desktop = isTauri() && !/Android|iPhone|iPad/.test(navigator.userAgent);

  constructor() {
    inject(Tooltips).listen();
    inject(ThemeService);
    // No system context menu (Reload, Inspect…) in the app; a text field or a selection keeps it,
    // for copy and paste. Kept in development, for Inspect.
    if (isTauri() && !isDevMode()) {
      document.addEventListener('contextmenu', (e) => {
        const editable = (e.target as Element).closest('input, textarea, [contenteditable]');
        if (!editable && !getSelection()?.toString()) e.preventDefault();
      });
    }
  }
}
