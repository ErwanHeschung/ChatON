import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import {
  FormControl,
  FormGroup,
  NonNullableFormBuilder,
  ReactiveFormsModule,
  Validators,
} from '@angular/forms';
import { Router } from '@angular/router';
import { CmdError, ConnectedUser } from '@models/Auth.model';
import { AuthService } from '@services/auth.service';
import { LucideCircleExclamationPoint, LucideDynamicIcon } from '@lucide/angular';
import { finalize } from 'rxjs';
import { ROUTES } from '@app/app.routes';
import { ConnectedUserStore } from '@stores/connected-user.store';
import { ModalService } from '@services/modal.service';

interface LoginForm {
  handle: FormControl<string>;
  nsec: FormControl<string>;
  password: FormControl<string>;
}

/** Imports a saved secret key for a handle (checked against the directory). */
@Component({
  selector: 'app-login',
  imports: [ReactiveFormsModule, LucideDynamicIcon],
  templateUrl: './login.html',
  styleUrl: './login.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class Login {
  private readonly fb = inject(NonNullableFormBuilder);
  private readonly authService = inject(AuthService);
  private readonly router = inject(Router);
  private readonly connectedUserStore = inject(ConnectedUserStore);
  private readonly modalService = inject(ModalService);

  public isPending = signal<boolean>(false);
  public errorIcon = LucideCircleExclamationPoint;

  public readonly loginForm: FormGroup<LoginForm> = this.fb.group({
    handle: ['', [Validators.required, Validators.pattern(/^@?[^@\s]+@[^@\s]+$/)]],
    nsec: ['', [Validators.required]],
    password: [''],
  });

  private readonly key = toSignal(this.loginForm.controls.nsec.valueChanges, { initialValue: '' });
  /** An encrypted export (NIP-49) asks for its password. */
  public readonly encrypted = computed(() => this.key().trim().startsWith('ncryptsec1'));

  public onSubmit(): void {
    if (this.loginForm.invalid) {
      this.loginForm.markAllAsTouched();
      return;
    }
    this.isPending.set(true);
    this.authService
      .importKey(this.loginForm.getRawValue())
      .pipe(finalize(() => this.isPending.set(false)))
      .subscribe({
        next: (user: ConnectedUser) => {
          this.connectedUserStore.setLoggedInUser(user);
          this.modalService.close();
          this.router.navigate([ROUTES.CHAT, ROUTES.DMS]);
        },
        error: (err: CmdError) => {
          const { handle, nsec, password } = this.loginForm.controls;
          switch (err.code) {
            case 'wrong_password':
              password.setErrors({ wrong: true });
              password.markAsTouched();
              break;
            case 'not_found':
              handle.setErrors({ notFound: true });
              break;
            case 'invalid':
              nsec.setErrors({ invalid: true });
              break;
            case 'key_mismatch':
              this.loginForm.setErrors({ mismatch: true });
              break;
            default:
              this.loginForm.setErrors({ unknown: true });
          }
        },
      });
  }
}
