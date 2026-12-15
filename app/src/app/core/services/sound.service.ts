import { computed, effect, inject, Injectable, signal, untracked } from '@angular/core';
import { listen } from '@tauri-apps/api/event';
import { CommunityUpdate } from '@models/Community.model';
import { DmMessage, roomKey } from '@models/Dm.model';
import { VoiceState } from '@models/Voice.model';
import { CommunityStore } from '@stores/community.store';
import { ConnectedUserStore } from '@stores/connected-user.store';
import { DmStore } from '@stores/dm.store';
import { PresenceStore } from '@stores/presence.store';
import { VoiceStore } from '@stores/voice.store';

/** The files in public/sounds (ElevenLabs sound effects; the ringtone from Eleven Music). */
export type Sound =
  | 'message'
  | 'mention'
  | 'ring'
  | 'join'
  | 'leave'
  | 'peer-join'
  | 'peer-leave'
  | 'mute'
  | 'unmute'
  | 'deafen'
  | 'undeafen'
  | 'share-start'
  | 'share-stop';

const KEY = 'chaton.sounds';

/**
 * The app's sounds. What others do chirps (a message, a mention, a call, someone in my room);
 * what I do taps (my microphone, my headphones, my screen). Do not disturb keeps the chirps
 * quiet, not the taps. Nothing for the conversation I'm looking at.
 */
@Injectable({ providedIn: 'root' })
export class SoundService {
  private readonly voice = inject(VoiceStore);
  private readonly dm = inject(DmStore);
  private readonly community = inject(CommunityStore);
  private readonly user = inject(ConnectedUserStore);
  private readonly presence = inject(PresenceStore);

  /** Off: no sound at all. Kept on this device. */
  public readonly on = signal(localStorage.getItem(KEY) !== 'off');
  private readonly alerts = computed(() => this.on() && this.presence.mine() !== 'dnd');
  /** Someone else has been in my room since I joined it. */
  private readonly answered = signal(false);
  /** My call, nobody has answered yet. */
  private readonly ringingOut = computed(() => {
    const state = this.voice.state();
    const me = this.user.user()?.pubkey;
    const alone = !!state?.participants.every((p) => p === me);
    return state?.target.type === 'call' && alone && !this.answered();
  });
  /** The ringtone, for a call to me (in) or mine (out): the same tune both ways. */
  private readonly rings = new Map<'in' | 'out', HTMLAudioElement>();

  constructor() {
    void listen<DmMessage>('dm', ({ payload }) => this.onDm(payload));
    void listen<CommunityUpdate>('community', ({ payload }) => {
      if (payload.type !== 'channel_message' || !payload.notify) return;
      const m = payload.message;
      if (m.author === this.me() || !this.alerts()) return;
      if (document.hasFocus() && this.community.channel() === m.channel) return;
      this.play(m.mention ? 'mention' : 'message');
    });
    let before: VoiceState | null = null;
    effect(() => {
      const now = this.voice.state();
      untracked(() => this.onVoice(before, now));
      before = now;
    });
    effect(() => this.ring('in', !!this.voice.ring() && this.alerts()));
    effect(() => this.ring('out', this.ringingOut() && this.on()));
  }

  public set(on: boolean): void {
    localStorage.setItem(KEY, on ? 'on' : 'off');
    this.on.set(on);
    if (on) this.play('message');
  }

  public play(sound: Sound): void {
    if (this.on()) void new Audio(`/sounds/${sound}.wav`).play().catch(() => undefined);
  }

  private me(): string | undefined {
    return this.user.user()?.pubkey;
  }

  private ring(way: 'in' | 'out', playing: boolean): void {
    const audio = this.rings.get(way);
    if (playing && !audio) {
      const next = new Audio('/sounds/ring.wav');
      next.loop = true;
      this.rings.set(way, next);
      void next.play().catch(() => undefined);
    } else if (!playing && audio) {
      audio.pause();
      this.rings.delete(way);
    }
  }

  private onDm(m: DmMessage): void {
    if (m.sender === this.me() || m.edited || m.call || !this.alerts()) return;
    if (!m.text && !m.attachment) return; // a group rename, a timer
    const key = roomKey(m.room);
    // A conversation I don't know yet is a request: requests don't ring (spec § 5).
    if (this.dm.conversations().find((c) => roomKey(c.room) === key)?.request ?? true) return;
    const looking = document.hasFocus() && !this.community.channel() && this.dm.selected() === key;
    if (!looking) this.play('message');
  }

  private onVoice(before: VoiceState | null, now: VoiceState | null): void {
    const me = this.me();
    if (now?.participants.some((p) => p !== me)) this.answered.set(true);
    if (JSON.stringify(before?.target) !== JSON.stringify(now?.target)) {
      if (!now?.participants.some((p) => p !== me)) this.answered.set(false);
      if (now) this.play('join');
      else if (before) this.play('leave');
      return;
    }
    if (!before || !now) return;
    const came = (a: string[], b: string[]) => a.some((p) => p !== me && !b.includes(p));
    if (came(now.participants, before.participants)) this.play('peer-join');
    else if (came(before.participants, now.participants)) this.play('peer-leave');
    if (now.deafened !== before.deafened) this.play(now.deafened ? 'deafen' : 'undeafen');
    else if (now.muted !== before.muted) this.play(now.muted ? 'mute' : 'unmute');
    if (now.sharing.some((p) => !before.sharing.includes(p))) this.play('share-start');
    else if (before.sharing.some((p) => !now.sharing.includes(p))) this.play('share-stop');
  }
}
