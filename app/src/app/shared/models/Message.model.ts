import { Attachment } from '@models/Media.model';
import { LinkPreview, Reaction, Poll, Schedule } from '@models/Community.model';

export interface Message {
  id: string;
  senderId: string;
  senderName: string;
  /** Remote picture URL, shown through `MediaService.picture`. */
  senderPicture?: string | null;
  text: string;
  timestamp: Date;
  status: MessageStatus;
  attachment?: Attachment | null;
  /** A group (re)naming: shown as a note, not a bubble. */
  subject?: string | null;
  /** Disappearing messages set to this many seconds, 0 = off. */
  timer?: number | null;
  /**
   * A call started or ended: a note. `joinable`: started, not ended, and I'm not in it.
   * `length`: on its end, from the invite to the end (4:07), when both are here.
   */
  call?: { id: string; ended: boolean; joinable: boolean; length?: string | null } | null;
  /** My DM that every other member has read: shows "Read". */
  seen?: boolean;
  /** Sent by me: my name shows in green. */
  mine?: boolean;
  /** The page of its first link, read by its author. */
  preview?: LinkPreview | null;
  /** A poll in a channel, with its votes (spec § 9, Sondage). */
  poll?: Poll | null;
  /** A scheduled event in a channel (spec § 9, Événement). */
  schedule?: Schedule | null;
  /** Its author changed its text. */
  edited?: boolean;
  /** Hidden from members by automod (I moderate). */
  automod?: boolean;
  /** Mine, with text: I may change it. */
  editable?: boolean;
  /** Shows a delete button: my own message, or I moderate the community. */
  deletable?: boolean;
  /** Answers a message: its author and text (null: it's gone). */
  reply?: { id: string; name: string; text: string | null; author?: string } | null;
  reactions?: Reaction[];
  pinned?: boolean;
  /** Text to highlight as mentions (`@lea@miaou.fr`, `@Gardien`, `@everyone`). */
  mentions?: string[];
  /** It mentions me: the row stands out. */
  mentionsMe?: boolean;
  /** What I may do with it (channels): reply, react, pin, start a thread on it. */
  can?: { reply: boolean; react: boolean; pin: boolean; thread: boolean };
  /** A forum topic: its title (its text's start when it has none). */
  topic?: string | null;
  /** A thread's root: how many messages its thread has, and when the last came. */
  replies?: number;
  lastReply?: Date | null;
}

/** Someone or something `@` can mention: what goes in the tags (`id`) and in the text. */
export interface MentionCandidate {
  /** A key (hex), a role id, or `everyone`. */
  id: string;
  kind: 'person' | 'role' | 'everyone';
  /** Shown in the list: a display name, a role's name. */
  name: string;
  /** Inserted in the message: `@lea@miaou.fr`, `@Gardien`, `@everyone`. */
  text: string;
  picture?: string | null;
  /** A role's color. */
  color?: string;
}

/** A message found by `search_messages` (core searches on this device). */
export interface SearchHit {
  id: string;
  author: string;
  text: string;
  created_at: number;
  /** A DM: its conversation. */
  room: string[] | null;
  /** A channel message: where it is. */
  community: string | null;
  channel: string | null;
}

export enum MessageStatus {
  PENDING,
  SENT,
}
