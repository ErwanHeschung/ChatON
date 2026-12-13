import { Receipt } from '@models/Dm.model';
import { Attachment } from '@models/Media.model';

// Shapes returned by core (`community::*`). Keys and ids are hex.

export interface Channel {
  id: string;
  name: string;
  /** A voice channel (spec § 11). */
  voice: boolean;
  /** A forum: each message outside a thread opens a topic (spec § 9, Forum). */
  forum: boolean;
  /** Who is in it (voice channels), by the relay. */
  participants: string[];
  /** Who of them moderators muted, or deafened (spec § 11). */
  muted: string[];
  deafened: string[];
  /** My permissions in this channel (spec § 9). */
  perms: Permission[];
  /** Its category's id; null: above the categories. */
  category: string | null;
  topic: string | null;
  /** Seconds between two messages of a member, 0: off. */
  slowmode: number;
  /** Most people in a voice channel, 0: no limit. */
  user_limit: number;
  /** A member without roles can't see it (spec § 9, Salons privés). */
  private: boolean;
  overrides: ChannelOverride[];
  /** A message from someone else since I last read it (text channels). */
  unread: boolean;
  /** Of those, the ones that mention me. */
  mentions: number;
}

/** What a channel allows and denies one target: a role id, `everyone` or a key. */
export interface ChannelOverride {
  target: string;
  allow: Permission[];
  deny: Permission[];
}

/** Groups channels; its id is stable, its name free (spec § 9, Salons et catégories). */
export interface Category {
  id: string;
  name: string;
}

/** What `edit_channel` changes; missing keeps it. */
export interface ChannelEdit {
  name?: string;
  topic?: string;
  slowmode?: number;
  user_limit?: number;
  /** Every override of the channel. */
  overrides?: ChannelOverride[];
}

export interface Community {
  id: string;
  relay: string;
  name: string;
  picture: string | null;
  channels: Channel[];
  /** In display order. */
  categories: Category[];
  /** My role ids, none for a plain member. */
  roles: string[];
  /** The owner's key, if the relay names one. */
  owner: string | null;
  /** My permissions in the community (spec § 9). */
  perms: Permission[];
  about: string | null;
  /** Shown before writing, until accepted on this device (spec § 9, Règles de la communauté). */
  rules: string | null;
  rules_accepted: boolean;
  /** A word or phrase per line, kept from members by their clients (spec § 9, Automodération). */
  automod: string | null;
  /** Shown in its instance's directory (spec § 9, Annuaire). */
  listed: boolean;
  banner: string | null;
  /** Every role, highest first, `everyone` last. */
  all_roles: Role[];
  /** Roles strictly below mine: those I may edit, move, delete and give. */
  manageable_roles: string[];
  /** End of my timeout (unix seconds), 0: none. */
  timeout: number;
  /** What notifies me here (this device). */
  notify: NotifyLevel;
  /** Its own emoji, `:name:` in messages (spec § 9, Emojis de la communauté). */
  emoji: { name: string; url: string }[];
}

/** A report I received, its message checked (spec § 9, Modération). */
export interface Report {
  id: string;
  reporter: string;
  reason: ReportReason;
  note: string;
  created_at: number;
  /** The message, as its author signed it: it stays even if they delete it. */
  message: string;
  channel: string;
  author: string;
  text: string;
  sent_at: number;
}

/** NIP-56's reasons. */
export const REPORT_REASONS = [
  'spam',
  'profanity',
  'nudity',
  'impersonation',
  'illegal',
  'malware',
  'other',
] as const;
export type ReportReason = (typeof REPORT_REASONS)[number];

export type NotifyLevel = 'all' | 'mentions' | 'none';

/** `["role", id, name, color, attr…]`: attrs are permissions, `hoist`, `mentionable` (spec § 9). */
export interface Role {
  id: string;
  name: string;
  /** `#rrggbb`, or empty. */
  color: string;
  attrs: string[];
}

export const EVERYONE = 'everyone';

/** A community in an instance's directory. */
export interface DirectoryEntry {
  id: string;
  name: string;
  about: string;
  members: number;
  invite: string;
}

/** What `update_community` changes; missing keeps it. */
export interface CommunityEdit {
  name?: string;
  about?: string;
  /** Empty removes them. */
  rules?: string;
  automod?: string;
  /** List in the instance's directory (with a new lasting invite), or not. */
  listed?: boolean;
  roles?: Role[];
  owner?: string;
  categories?: Category[];
  /** Every channel, in order, each in its category. */
  channels?: { id: string; category: string | null }[];
}

/**
 * Role colors to pick from: data, sent in the role tag, so plain hex. Readable on the frame
 * (4.5:1 and up), never the accent green (it means "me" and selection).
 */
export const ROLE_COLORS = [
  '#e5a50a',
  '#f6a86b',
  '#f48fb1',
  '#e879f9',
  '#c4a7ff',
  '#8ea2ff',
  '#60b8fa',
  '#3fd0e0',
  '#c9c5e8',
];

export interface Member {
  pubkey: string;
  roles: string[];
  owner: boolean;
  /** Below me in the hierarchy: I may act on them, given the permission. */
  manageable: boolean;
  /** Their highest colored role's color. */
  color: string | null;
  /** Their highest `hoist` role: the section they're listed under. */
  hoist: string | null;
  /** End of their timeout (unix seconds), 0: none. */
  timeout: number;
}

/** An invite that still works (spec § 9, Invitations). */
export interface InviteInfo {
  code: string;
  /** What to share. */
  text: string;
  author: string;
  created_at: number;
  /** Unix seconds, 0: never. */
  expires: number;
  /** 0: no limit. */
  max_uses: number;
  /** Joins with it (0 when I can't see them). */
  uses: number;
}

/** A running ban (spec § 9, Modération). */
export interface Ban {
  pubkey: string;
  by: string;
  reason: string | null;
  at: number;
}

/** One line of the audit log, newest first. */
export interface AuditEntry {
  id: string;
  at: number;
  actor: string;
  action:
    | 'roles'
    | 'timeout'
    | 'kick'
    | 'ban'
    | 'unban'
    | 'delete_message'
    | 'edit'
    | 'create_channel'
    | 'delete_channel'
    | 'leave';
  target: string | null;
  /** Where it happened, when it's a channel. */
  channel: string | null;
  reason: string | null;
  /** `roles`: those given. */
  roles: string[];
  /** `timeout`: its end, 0: lifted. */
  until: number;
}

/** What a moderator does to a member from the list. */
export type Moderation = 'kick' | 'ban' | 'timeout';

/** Permission names (spec § 9); core computes who has which. */
export type Permission =
  | 'administrator'
  | 'manage_community'
  | 'manage_channels'
  | 'manage_roles'
  | 'manage_invites'
  | 'create_invite'
  | 'kick_members'
  | 'ban_members'
  | 'moderate_members'
  | 'view_audit_log'
  | 'manage_messages'
  | 'mention_everyone'
  | 'view_channel'
  | 'send_messages'
  | 'attach_files'
  | 'add_reactions'
  | 'connect'
  | 'speak'
  | 'stream'
  | 'mute_members'
  | 'move_members';

export interface ChannelMessage {
  id: string;
  channel: string;
  author: string;
  text: string;
  created_at: number;
  attachment: Attachment | null;
  /** The message this one answers (spec § 9, Messages). */
  reply_to: { id: string; author: string } | null;
  /** By emoji, in the order they first came. */
  reactions: Reaction[];
  pinned: boolean;
  /** Who it mentions: keys, role ids, `everyone` (spec § 9, Messages). */
  mentions: string[];
  /** It mentions me (and isn't mine). */
  mention: boolean;
  /** When its author last edited it (unix seconds). */
  edited: number | null;
  /** The page of its first link, read by its author (spec § 9). */
  preview: LinkPreview | null;
  /** The root of the thread it's in: not shown in the channel (spec § 9, Fil). */
  thread: string | null;
  /** A forum topic's title (spec § 9, Forum). */
  subject: string | null;
  /** A root: how many messages its thread has, and when the last came. */
  replies: number;
  last_reply: number | null;
  /** A poll, with its votes (spec § 9, Sondage). */
  poll: Poll | null;
  /** A scheduled event, with its answers (spec § 9, Événement). */
  schedule: Schedule | null;
  /** Hidden from members by automod: only moderators see it. */
  automod: boolean;
}

export type RsvpStatus = 'accepted' | 'tentative' | 'declined';

export interface Schedule {
  title: string;
  /** Unix seconds. */
  start: number;
  end: number | null;
  location: string | null;
  going: string[];
  maybe: string[];
  mine: RsvpStatus | null;
}

export interface Poll {
  options: { id: string; label: string; voters: string[] }[];
  multiple: boolean;
  /** Unix seconds; null: no end. */
  ends_at: number | null;
  /** My choices (option ids). */
  mine: string[];
  voters: number;
}

/** What a page said, read by the sender: the reader never contacts the site. */
export interface LinkPreview {
  url: string;
  title: string;
  description: string;
}

export interface Reaction {
  emoji: string;
  count: number;
  /** One of them is mine. */
  mine: boolean;
}

/** `community` events from core's listener. */
export type CommunityUpdate =
  | {
      type: 'channel_message';
      message: ChannelMessage;
      /** Core notified (desktop): where, or null. */
      notify: string | null;
    }
  | { type: 'deleted'; channel: string; ids: string[] }
  /** Reactions or pins changed: read the channel again. */
  | { type: 'channel_changed'; channel: string }
  | { type: 'communities' }
  | { type: 'blocks' }
  /** A DM group's members changed: read the conversations again (spec § 15). */
  | { type: 'rooms' }
  /** `who` is typing in `channel`, or in the DM conversation `room` (spec § 9, § 5). */
  | { type: 'typing'; who: string; channel: string | null; room: string[] | null }
  | { type: 'read'; room: string[]; receipt: Receipt };

export const ROLE_ADMIN = 'admin';
export const ROLE_MODERATOR = 'moderator';
