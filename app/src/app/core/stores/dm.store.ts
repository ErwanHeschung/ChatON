import { computed, effect, inject, signal } from '@angular/core';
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
import { CmdError } from '@models/Auth.model';
import { CommunityUpdate } from '@models/Community.model';
import {
  Conversation,
  DmMessage,
  Peer,
  Privacy,
  Receipt,
  peerLabel,
  peerName,
  roomKey,
} from '@models/Dm.model';
import { ConnectedUserStore } from '@stores/connected-user.store';
import { MediaService } from '@services/media.service';
import { UserShort } from '@models/User.model';

/** The disappearing-message delays offered, in seconds (spec § 5). */
export const TIMERS = [
  { ttl: 0, label: $localize`:@@timer.none:Off` },
  { ttl: 3_600, label: $localize`:@@timer.hour:1 hour` },
  { ttl: 86_400, label: $localize`:@@timer.day:1 day` },
  { ttl: 604_800, label: $localize`:@@timer.week:1 week` },
];

/** A delay as shown; one set elsewhere may not be in `TIMERS`. */
export const timerLabel = (ttl: number | null | undefined): string =>
  TIMERS.find((t) => t.ttl === ttl)?.label ?? $localize`:@@timer.seconds:${ttl}:ttl: s`;

const code = (e: unknown): CmdError['code'] => (e as CmdError).code ?? 'internal';

/** Private conversations, 1:1 and groups. Everything comes from core; nothing is decrypted here. */
export const DmStore = signalStore(
  { providedIn: 'root' },
  withState({
    conversations: [] as Conversation[],
    peers: {} as Record<string, Peer>,
    /** Room key (`roomKey`) of the open conversation. */
    selected: null as string | null,
    messages: [] as DmMessage[],
    /** The message my next one answers. */
    replyTo: null as string | null,
    searchError: null as CmdError['code'] | null,
    sendError: null as CmdError['code'] | null,
    /** Members already in the group that "Add people" starts from. */
    groupDraft: [] as string[],
    /** "Add people" adds to the open group (mine, in MLS) instead of starting a new one. */
    groupAdd: false,
    /** My blocks and my instance's rules (core). */
    privacy: null as Privacy | null,
    /** Read receipts sent and shown, on all my devices (spec § 5). */
    receiptsOn: false,
    /** What the other members of the open conversation last read. */
    receipts: [] as Receipt[],
    /** Room keys with a message from someone else since I last opened them. */
    // ponytail: this session only, core keeps no DM read mark; persist it there if a restart should keep it.
    unread: [] as string[],
  }),
  withComputed((store, user = inject(ConnectedUserStore)) => {
    const room = computed(() => store.selected()?.split(',') ?? []);
    const open = computed(() =>
      store.conversations().find((c) => roomKey(c.room) === store.selected()),
    );
    const isGroup = computed(() => room().length > 2);
    return {
      room,
      isGroup,
      /** I created the open group, in MLS: I add and remove its people (spec § 15). */
      manage: computed(
        () =>
          isGroup() && !open()?.left && !!open()?.owner && open()?.owner === user.user()?.pubkey,
      ),
      /** I'm out of the open group: read, don't write. */
      left: computed(() => !!open()?.left),
      /** The open group is in MLS and I'm in it: I can leave it. */
      canLeave: computed(() => isGroup() && !!open()?.id && !open()?.left),
      /** The open conversation is a request: show who's asking, offer to block. */
      request: computed(() => (open()?.request ? open() : undefined)),
      chats: computed(() => store.conversations().filter((c) => !c.request)),
      /** Conversations (not requests) with something new: the Activity view and the nav's count. */
      unreadChats: computed(() =>
        store.conversations().filter((c) => !c.request && store.unread().includes(roomKey(c.room))),
      ),
      requests: computed(() => store.conversations().filter((c) => c.request)),
      /** How long messages last in the open conversation, 0 = for good: its latest timer. */
      timer: computed(
        () => [...store.messages()].reverse().find((m) => m.timer != null)?.timer ?? 0,
      ),
      /** Someone in the open conversation whose handle now leads to another key. */
      keyChanged: computed(() => room().find((pk) => store.peers()[pk]?.key_changed)),
    };
  }),
  withMethods((store, user = inject(ConnectedUserStore), media = inject(MediaService)) => {
    const resolvePeer = async (pubkey: string, refresh = false) => {
      if (store.peers()[pubkey] && !refresh) {
        return;
      }
      const peer = await invoke<Peer>('peer', { pubkey });
      patchState(store, (s) => ({ peers: { ...s.peers, [pubkey]: peer } }));
    };
    const label = (pubkey: string) => peerName(store.peers()[pubkey], pubkey);
    const handle = (pubkey: string) => peerLabel(store.peers()[pubkey], pubkey);
    const others = (key: string) => key.split(',').filter((pk) => pk !== user.user()?.pubkey);

    /** Messages of `key`, without clearing what's shown (after a send that partly failed). */
    const reload = async (key: string) => {
      const messages = await invoke<DmMessage[]>('messages', { room: key.split(',') });
      if (store.selected() === key) {
        patchState(store, { messages });
      }
    };

    const select = async (key: string | null) => {
      patchState(store, (s) => ({
        selected: key,
        messages: [],
        replyTo: null,
        receipts: [],
        sendError: null,
        unread: s.unread.filter((k) => k !== key),
      }));
      if (key) {
        await reload(key);
        const receipts = await invoke<Receipt[]>('receipts_in', { room: key.split(',') });
        if (store.selected() === key) patchState(store, { receipts });
      }
    };

    // Same path for incoming (`dm` event) and sent messages.
    const receive = (message: DmMessage) => {
      const key = roomKey(message.room);
      if (message.edited) {
        // An edit: the message as it now reads, in its place (spec § 5).
        patchState(store, (s) => ({
          conversations: s.conversations.map((c) =>
            roomKey(c.room) === key && c.last.id === message.id ? { ...c, last: message } : c,
          ),
          messages: s.messages.map((m) => (m.id === message.id ? message : m)),
        }));
        return;
      }
      patchState(store, (s) => {
        const old = s.conversations.find((c) => roomKey(c.room) === key);
        // Core sends what it knows; a request ends when I write (spec § 5).
        const mine = message.sender === user.user()?.pubkey;
        const conversation = {
          room: message.room,
          id: old?.id ?? null,
          owner: old?.owner ?? null,
          left: old?.left ?? false,
          subject: message.subject ?? old?.subject ?? null,
          last: message,
          request: (old?.request ?? true) && !mine,
        };
        return {
          conversations: [conversation, ...s.conversations.filter((c) => c !== old)],
          unread:
            mine || s.selected === key || s.unread.includes(key) ? s.unread : [...s.unread, key],
          messages:
            s.selected === key && !s.messages.some((m) => m.id === message.id)
              ? [...s.messages, message]
              : s.messages,
        };
      });
      message.room.forEach((pk) => void resolvePeer(pk));
    };

    /** Sends in the open conversation. Partly delivered: core kept my copy, show it. */
    const deliver = async (send: (room: string[]) => Promise<DmMessage>) => {
      const key = store.selected();
      if (!key) {
        return;
      }
      try {
        receive(await send(key.split(',')));
        patchState(store, { sendError: null });
      } catch (e) {
        patchState(store, { sendError: code(e) });
        void reload(key);
      }
    };

    const load = async () => {
      const conversations = await invoke<Conversation[]>('conversations');
      patchState(store, { conversations });
      const keys = new Set(conversations.flatMap((c) => c.room));
      await Promise.all([...keys].map((pk) => resolvePeer(pk)));
    };

    const loadPrivacy = async () => {
      const [privacy, receiptsOn] = await Promise.all([
        invoke<Privacy>('privacy'),
        invoke<boolean>('receipts'),
      ]);
      patchState(store, { privacy, receiptsOn });
    };

    /** After my blocks or a group's members changed: what's shown changes too. */
    const refresh = async () => {
      const id = store.conversations().find((c) => roomKey(c.room) === store.selected())?.id;
      await Promise.all([load(), loadPrivacy()]);
      // A group whose members changed has a new key: stay in it.
      const moved = id && store.conversations().find((c) => c.id === id);
      if (moved && roomKey(moved.room) !== store.selected()) {
        await select(roomKey(moved.room));
        return;
      }
      const key = store.selected();
      if (key) await reload(key);
    };

    return {
      select,
      receive,
      refresh,
      loadPrivacy,

      /** Blocks or unblocks a person (`key`) or a whole instance (`instance`), for me only. */
      async setBlocked(target: { key?: string; instance?: string }, blocked: boolean) {
        await invoke('set_blocked', { ...target, blocked });
        await refresh();
      },
      /** The 12 groups of 5 digits to compare with `pubkey`'s. */
      safetyNumber: (pubkey: string) => invoke<string>('safety_number', { pubkey }),
      /** Safety numbers compared (or not any more); verifying also accepts a changed key. */
      async setVerified(pubkey: string, verified: boolean) {
        const peer = await invoke<Peer>('set_verified', { pubkey, verified });
        patchState(store, (s) => ({ peers: { ...s.peers, [pubkey]: peer } }));
      },
      /** Their new key is fine: no more warning. */
      async acceptKey(pubkey: string) {
        const peer = await invoke<Peer>('accept_key', { pubkey });
        patchState(store, (s) => ({ peers: { ...s.peers, [pubkey]: peer } }));
      },
      /** Resolves a key's profile once, for `label` (also used for community members). */
      resolve: resolvePeer,
      /** Their name as shown. */
      label,
      /** Their full `@pseudo@instance`, for a mention or the profile. */
      handle,
      others,

      /** The group's name, else its other members' names. */
      title(key: string) {
        const subject = store.conversations().find((c) => roomKey(c.room) === key)?.subject;
        return subject ?? others(key).map(label).join(', ');
      },

      /** A row's person or group: a 1:1 shows the other person, a group its name and size. */
      card(key: string): UserShort {
        const people = others(key);
        if (people.length > 1) {
          const subject = store.conversations().find((c) => roomKey(c.room) === key)?.subject;
          const title = subject ?? people.map(label).join(', ');
          return { id: key, username: `${title} (${people.length + 1})` };
        }
        const pubkey = people[0] ?? key;
        return { id: pubkey, username: label(pubkey), picture: store.peers()[pubkey]?.picture };
      },

      async load() {
        await Promise.all([load(), loadPrivacy().catch(() => undefined)]);
      },

      /** Finds `@pseudo@instance` and opens the 1:1 with them. */
      async search(handle: string) {
        try {
          const peer = await invoke<Peer>('search_handle', { handle });
          patchState(store, (s) => ({
            peers: { ...s.peers, [peer.pubkey]: peer },
            searchError: null,
          }));
          // Core sorts rooms by key bytes: the same order as lowercase hex strings.
          await select(roomKey([user.user()?.pubkey ?? '', peer.pubkey].sort()));
        } catch (e) {
          patchState(store, { searchError: code(e) });
        }
      },

      async send(text: string) {
        if (!text.trim()) return;
        const reply = store.replyTo();
        patchState(store, { replyTo: null });
        await deliver((room) => invoke<DmMessage>('send_dm', { room, text, reply }));
      },

      /** The message the next one answers; null: none. */
      replyingTo(id: string | null) {
        patchState(store, { replyTo: id });
      },

      /** Adds or removes my `emoji` on message `id` of the open conversation. */
      async react(id: string, emoji: string, on: boolean) {
        const key = store.selected();
        if (!key) return;
        try {
          await invoke('react_dm', { room: key.split(','), id, emoji, on });
        } catch (e) {
          patchState(store, { sendError: code(e) });
        }
        await reload(key);
      },

      /** Deletes my message `id` of the open conversation, for everyone. */
      async remove(id: string) {
        const key = store.selected();
        if (!key) return;
        try {
          await invoke('delete_dm', { room: key.split(','), id });
          patchState(store, { sendError: null });
        } catch (e) {
          patchState(store, { sendError: code(e) });
        }
        await refresh();
      },

      /** Changes the text of my message `id` in the open conversation. */
      async edit(id: string, text: string) {
        const key = store.selected();
        if (!key || !text.trim()) return;
        try {
          receive(await invoke<DmMessage>('edit_dm', { room: key.split(','), id, text }));
          patchState(store, { sendError: null });
        } catch (e) {
          patchState(store, { sendError: code(e) });
        }
      },

      async sendFile(file: File) {
        await deliver((room) =>
          media.upload<DmMessage>('send_dm_file', file, { room: room.join(',') }),
        );
      },

      /** Creates a group (its first event is its name) and opens it. Null when done. */
      async createGroup(members: string[], subject: string): Promise<CmdError['code'] | null> {
        try {
          const message = await invoke<DmMessage>('name_group', { room: members, subject });
          receive(message);
          await select(roomKey(message.room));
          return null;
        } catch (e) {
          return code(e);
        }
      },

      async rename(subject: string) {
        if (subject.trim()) {
          await deliver((room) => invoke<DmMessage>('name_group', { room, subject }));
        }
      },

      async setTimer(ttl: number) {
        await deliver((room) => invoke<DmMessage>('set_dm_timer', { room, ttl }));
      },

      /** Leaves the open group; its conversation stays, read-only. */
      async leave() {
        const key = store.selected();
        if (key) {
          await invoke('leave_room', { room: key.split(',') });
          await refresh();
        }
      },

      async setReceipts(on: boolean) {
        await invoke('set_receipts', { on });
        patchState(store, { receiptsOn: on });
        const key = store.selected();
        const receipts = key
          ? await invoke<Receipt[]>('receipts_in', { room: key.split(',') })
          : [];
        patchState(store, { receipts });
      },

      setGroupDraft(members: string[], add = false) {
        patchState(store, { groupDraft: members, groupAdd: add });
      },

      /** The open group's people become `members` (me added by core). Null when done. */
      async setMembers(members: string[]): Promise<CmdError['code'] | null> {
        const key = store.selected();
        if (!key) {
          return 'internal';
        }
        try {
          const room = await invoke<string[]>('set_room_members', {
            room: key.split(','),
            members,
          });
          await load();
          await select(roomKey(room));
          return null;
        } catch (e) {
          return code(e);
        }
      },
    };
  }),
  withHooks({
    onInit(store) {
      const user = inject(ConnectedUserStore);
      void listen<DmMessage>('dm', (event) => store.receive(event.payload));
      void listen<CommunityUpdate>('community', ({ payload }) => {
        if (payload.type === 'blocks' || payload.type === 'rooms') void store.refresh();
        // Their latest receipt replaces the one before (spec § 5).
        if (payload.type === 'read' && roomKey(payload.room) === store.selected()) {
          const r = payload.receipt;
          patchState(store, (s) => ({
            receipts: s.receipts.some((o) => o.reader === r.reader && o.at >= r.at)
              ? s.receipts
              : [...s.receipts.filter((o) => o.reader !== r.reader), r],
          }));
        }
      });
      // I read the newest message of others in the open conversation, while the app shows it.
      // Never to a request (spec § 5); core sends nothing when receipts are off.
      const visible = signal(!document.hidden);
      document.addEventListener('visibilitychange', () => visible.set(!document.hidden));
      let told = '';
      effect(() => {
        const key = store.selected();
        const me = user.user()?.pubkey;
        const last = [...store.messages()].reverse().find((m) => m.sender !== me);
        if (!key || !last || !visible() || !store.receiptsOn() || store.request() || store.left())
          return;
        if (told === key + last.id) return;
        told = key + last.id;
        invoke('read_dm', { room: key.split(','), id: last.id }).catch(() => undefined);
      });
    },
  }),
);
