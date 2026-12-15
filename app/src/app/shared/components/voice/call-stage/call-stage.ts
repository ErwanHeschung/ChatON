import { ChangeDetectionStrategy, Component, computed, inject, signal } from '@angular/core';
import {
  LucideDynamicIcon,
  LucideEye,
  LucideHeadphoneOff,
  LucideHeadphones,
  LucideLock,
  LucideMic,
  LucideMicOff,
  LucidePhoneOff,
  LucideScreenShare,
  LucideScreenShareOff,
  LucideVolume2,
} from '@lucide/angular';
import { Avatar } from '@components/avatar/avatar';
import { toggleShare } from '@components/voice/screen-picker/screen-picker';
import { ProfileDirective } from '@directives/profile';
import { ModalService } from '@services/modal.service';
import { CommunityStore } from '@stores/community.store';
import { ConnectedUserStore } from '@stores/connected-user.store';
import { DmStore } from '@stores/dm.store';
import { VoiceStore } from '@stores/voice.store';

/** Atop the conversation or community I'm talking in: who's there, who speaks, how long, and the controls. */
@Component({
  selector: 'app-call-stage',
  imports: [LucideDynamicIcon, Avatar, ProfileDirective],
  templateUrl: './call-stage.html',
  styleUrl: './call-stage.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class CallStage {
  protected readonly voice = inject(VoiceStore);
  private readonly dm = inject(DmStore);
  private readonly community = inject(CommunityStore);
  private readonly user = inject(ConnectedUserStore);
  private readonly modal = inject(ModalService);
  protected readonly icons = {
    mic: LucideMic,
    micOff: LucideMicOff,
    headphones: LucideHeadphones,
    headphonesOff: LucideHeadphoneOff,
    hangUp: LucidePhoneOff,
    lock: LucideLock,
    share: LucideScreenShare,
    shareOff: LucideScreenShareOff,
    channel: LucideVolume2,
    watch: LucideEye,
  };
  protected readonly e2e = $localize`:@@voice.e2e:End-to-end encrypted: your instance can't listen.`;
  protected readonly muteTitle = $localize`:@@voice.mute:Mute`;
  protected readonly unmuteTitle = $localize`:@@voice.unmute:Unmute`;
  protected readonly deafenTitle = $localize`:@@voice.deafen:Deafen`;
  protected readonly undeafenTitle = $localize`:@@voice.undeafen:Undeafen`;
  protected readonly shareTitle = $localize`:@@screen.share:Share your screen`;
  protected readonly stopShareTitle = $localize`:@@screen.stop:Stop sharing`;
  protected readonly hangUpTitle = $localize`:@@voice.hang-up:Hang up`;
  protected readonly leaveTitle = $localize`:@@voice.leave:Leave voice`;
  protected readonly picking = signal(false);

  /** A voice channel's name; a call's conversation is already in the header. */
  protected readonly channel = computed(() => {
    const target = this.voice.state()?.target;
    if (target?.type !== 'channel') return null;
    const community = this.community.communities().find((c) => c.id === target.community);
    return community?.channels.find((c) => c.id === target.channel)?.name ?? null;
  });

  /** Me first, then who's in; in a call, the others called and not in yet, waiting. */
  protected readonly people = computed(() => {
    const state = this.voice.state();
    const me = this.user.user()?.pubkey;
    if (!state || !me) return [];
    const called = state.target.type === 'call' ? state.target.room : [];
    const ids = [me, ...new Set([...state.participants, ...called].filter((pk) => pk !== me))];
    return ids.map((pk) => ({
      id: pk,
      username: this.dm.label(pk),
      picture: this.dm.peers()[pk]?.picture,
      speaking: state.speaking.includes(pk),
      waiting: !state.participants.includes(pk),
      sharing: state.sharing.includes(pk),
      muted: pk === me && (state.muted || state.deafened || !state.microphone),
    }));
  });

  /** My call, nobody else in it yet. */
  protected readonly ringing = computed(
    () =>
      this.voice.state()?.target.type === 'call' && this.people().every((p, i) => !i || p.waiting),
  );

  protected async toggleShare(): Promise<void> {
    this.picking.set(true);
    await toggleShare(this.voice, this.modal).finally(() => this.picking.set(false));
  }
}
