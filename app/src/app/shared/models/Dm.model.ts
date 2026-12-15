import { Attachment } from '@models/Media.model';
import { LinkPreview, Reaction } from '@models/Community.model';

// Shapes returned by core (`dm::Message`, `session::{Peer, Conversation}`). Keys are hex.

/** `reader` read message `id` of a conversation, and what came before (spec § 5). */
export interface Receipt {
  reader: string;
  id: string;
  /** Unix seconds. */
  at: number;
}

export interface DmMessage {
  id: string;
  sender: string;
  /** Every member, sender included, sorted by core: the conversation (spec § 5). */
  room: string[];
  text: string;
  created_at: number;
  /** Group name set by this message (empty text then). */
  subject: string | null;
  attachment: Attachment | null;
  /** A call invite or its end (empty text then). */
  call: { id: string; ended: boolean } | null;
  /** When its author last edited it (unix seconds). */
  edited: number | null;
  preview: LinkPreview | null;
  /** Sets how long the conversation's messages last, in seconds; 0 = for good (empty text then). */
  timer: number | null;
  /** When this message disappears (unix seconds). */
  expires_at: number | null;
  /** The message it answers (spec § 5). */
  reply_to: { id: string; author: string } | null;
  /** By emoji, in the order they first came. */
  reactions: Reaction[];
}

/** The profile card's colors and images (spec § 3). */
export interface ProfileStyle {
  /** Two `#rrggbb`, top and bottom, or none. */
  colors: string[];
  layers: Layer[];
}

/** An image on the card: center (`x`, `y`) and width (`w`) in card widths, rotation `r` in
 * degrees, opacity `o`. */
export interface Layer {
  url: string;
  x: number;
  y: number;
  w: number;
  r: number;
  o: number;
}

export interface Peer {
  /** Verified `pseudo@instance`, null if the key's profile doesn't resolve back to it. */
  handle: string | null;
  pubkey: string;
  npub: string;
  /** Profile picture URL, only if hosted on the peer's own instance. */
  picture: string | null;
  /** Free name, not unique: shown everywhere, the handle on the profile. */
  display_name: string | null;
  /** Bio, banner and card style (spec § 3), images on their own instance only. */
  about: string | null;
  banner: string | null;
  style: ProfileStyle;
  /** I compared our safety numbers. */
  verified: boolean;
  /** Its handle led to another key before: maybe not the same person. */
  key_changed: boolean;
}

/** A 1:1 (2 members) or a group (up to 50 in MLS, 10 otherwise). */
export interface Conversation {
  room: string[];
  /** Its MLS room (spec § 15): stays the same while its members change. */
  id: string | null;
  /** Who may add and remove people: the MLS group's creator. */
  owner: string | null;
  /** I left this group, or was taken out: read-only. */
  left: boolean;
  subject: string | null;
  last: DmMessage;
  /** A message request: I never wrote here. Doesn't notify, listed apart. */
  request: boolean;
}

/** My blocks (core `block::Blocks`), private to me. */
export interface Blocks {
  keys: string[];
  /** Domains: `b.fr`, `localhost:8098`. */
  instances: string[];
}

/** What my instance refuses (core `block::Rules`). */
export interface Privacy {
  blocks: Blocks;
  rules: { mode: string; instances: string[] };
}

/** "lea@chaton.fr" → "chaton.fr". */
export const instanceOf = (handle: string | null | undefined): string | null =>
  handle?.split('@')[1]?.toLowerCase() ?? null;

/** One string per conversation, the same for every member. */
export const roomKey = (room: string[]): string => room.join(',');

/** "@lea@chaton.fr" → ["@lea", "@chaton.fr"], so the UI shows the instance apart; else [label, ""]. */
export function splitHandle(label: string): [string, string] {
  const at = label.lastIndexOf('@');
  return label.startsWith('@') && at > 0 ? [label.slice(0, at), label.slice(at)] : [label, ''];
}

/** A label as typed in a message to mention them: `@lea@miaou.fr`, or `@npub1…`. */
export function handleText(label: string): string {
  return label.startsWith('@') ? label : `@${label}`;
}

/** What the app shows for someone: their name, else their pseudo, else a shortened npub. The handle is on their profile. */
export function peerName(peer: Peer | undefined, pubkey: string): string {
  return peer?.display_name || peer?.handle?.split('@')[0] || peerLabel(peer, pubkey);
}

/** The full handle, for a mention or the profile, else a shortened npub. */
export function peerLabel(peer: Peer | undefined, pubkey: string): string {
  if (peer?.handle) {
    return `@${peer.handle}`;
  }
  const npub = peer?.npub ?? pubkey;
  return `${npub.slice(0, 12)}…${npub.slice(-6)}`;
}
