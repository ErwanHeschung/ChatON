import { computed, inject } from '@angular/core';
import {
  patchState,
  signalStore,
  withComputed,
  withHooks,
  withMethods,
  withState,
} from '@ngrx/signals';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { CommunityUpdate } from '@models/Community.model';
import { DmMessage, roomKey } from '@models/Dm.model';
import { CommunityStore } from '@stores/community.store';
import { DmStore } from '@stores/dm.store';

/** While I type, one signal at most this often (spec § 9 and § 5). */
const SEND_EVERY_MS = 5000;
/** Someone shows as typing this long after their last signal. */
const SHOWN_MS = 7000;

/** Who is typing where (a channel id or a room key), until when (ms). Core sends and reads. */
export const TypingStore = signalStore(
  { providedIn: 'root' },
  withState({ typing: {} as Record<string, Record<string, number>>, now: Date.now() }),
  withComputed((store, dm = inject(DmStore), community = inject(CommunityStore)) => {
    const open = computed(() => community.channel() ?? dm.selected());
    return {
      open,
      /** Who types in the open conversation, as labels. */
      here: computed(() => {
        const key = open();
        const now = store.now();
        return Object.entries((key && store.typing()[key]) || {})
          .filter(([, until]) => until > now)
          .map(([pk]) => dm.label(pk));
      }),
    };
  }),
  withMethods((store, dm = inject(DmStore), community = inject(CommunityStore)) => {
    let last = { key: '', at: 0 };
    const set = (key: string, who: string, until: number | null) =>
      patchState(store, (s) => {
        const people = { ...s.typing[key] };
        if (until) people[who] = until;
        else delete people[who];
        return { typing: { ...s.typing, [key]: people }, now: Date.now() };
      });
    return {
      /** I typed in the open conversation: the others learn it, not on every key. */
      typed() {
        const key = store.open();
        if (!key || (last.key === key && Date.now() - last.at < SEND_EVERY_MS)) return;
        last = { key, at: Date.now() };
        const channel = community.channel();
        if (channel) {
          invoke('typing_in_channel', { community: community.selected(), channel }).catch(
            () => undefined,
          );
        } else if (!dm.request() && !dm.left()) {
          // Never to a request: only where I already wrote (spec § 5).
          invoke('typing_in_dm', { room: key.split(',') }).catch(() => undefined);
        }
      },
      seen: (key: string, who: string) => set(key, who, Date.now() + SHOWN_MS),
      /** Their message came: they're done typing. */
      done: (key: string, who: string) => set(key, who, null),
    };
  }),
  withHooks({
    onInit(store) {
      void listen<CommunityUpdate>('community', ({ payload }) => {
        if (payload.type === 'typing') {
          store.seen(payload.channel ?? roomKey(payload.room ?? []), payload.who);
        } else if (payload.type === 'channel_message') {
          store.done(payload.message.channel, payload.message.author);
        }
      });
      void listen<DmMessage>('dm', ({ payload }) =>
        store.done(roomKey(payload.room), payload.sender),
      );
      setInterval(() => patchState(store, { now: Date.now() }), 1000);
    },
  }),
);
