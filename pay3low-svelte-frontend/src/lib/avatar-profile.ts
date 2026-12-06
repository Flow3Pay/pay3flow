/**
 * Locally generated avatar variants for OTC wallets.
 *
 * The studio keeps its history in this browser only. When a verified OTC
 * session exists, the chosen image is also stored by the server so every
 * public offer and deal shared by the wallet uses the same picture.
 */
import { writable } from "svelte/store";
import { identiconDataUri } from "$lib/otc/identicon";
import { setAvatar, type Session, type VerifiedWallet } from "$lib/otc/service";

export const OTC_SESSION_KEY = "pay3flow.otc.session.v1";
const HISTORY_PREFIX = "pay3flow.avatar.history.v1:";
const MAX_VARIANTS = 20;

export interface AvatarPalette {
  id: string;
  color: string;
  en: string;
  ru: string;
  hy: string;
}

export interface AvatarVariant {
  seed: string;
  /** null keeps the deterministic hue derived from the wallet address. */
  color: string | null;
  avatar: string;
  created_at: number;
}

export interface AvatarTarget {
  identity: string;
  /** Address-only avatar used before any local or server variant. */
  fallback: string;
  avatar: string;
  token: string;
  verified: boolean;
  wallet: VerifiedWallet | null;
}

interface StoredHistory {
  identity: string;
  variants: AvatarVariant[];
  index: number;
  updated_at: number;
}

/** Bumped after a save so every mounted avatar can re-read the local selection. */
export const avatarRevision = writable(0);

export const AVATAR_PALETTES: AvatarPalette[] = [
  { id: "lime", color: "#8dcb00", en: "Lime", ru: "Лайм", hy: "Լայմ" },
  { id: "green", color: "#2f9e61", en: "Green", ru: "Зелёный", hy: "Կանաչ" },
  { id: "teal", color: "#159d92", en: "Teal", ru: "Бирюзовый", hy: "Ծովականաչ" },
  { id: "cyan", color: "#28a8d8", en: "Cyan", ru: "Голубой", hy: "Երկնագույն" },
  { id: "blue", color: "#3f7de0", en: "Blue", ru: "Синий", hy: "Կապույտ" },
  { id: "indigo", color: "#5b63d8", en: "Indigo", ru: "Индиго", hy: "Ինդիգո" },
  { id: "purple", color: "#8a5cd6", en: "Purple", ru: "Фиолетовый", hy: "Մանուշակագույն" },
  { id: "pink", color: "#d65c9f", en: "Pink", ru: "Розовый", hy: "Վարդագույն" },
  { id: "red", color: "#d43d35", en: "Red", ru: "Красный", hy: "Կարմիր" },
  { id: "orange", color: "#e07a2d", en: "Orange", ru: "Оранжевый", hy: "Նարնջագույն" },
  { id: "yellow", color: "#d9b521", en: "Yellow", ru: "Жёлтый", hy: "Դեղին" },
  { id: "olive", color: "#7d9b2e", en: "Olive", ru: "Оливковый", hy: "Ձիթապտղագույն" },
  { id: "slate", color: "#556b7a", en: "Slate", ru: "Сланцевый", hy: "Մոխրագույն-կապույտ" },
  { id: "gray", color: "#77837a", en: "Gray", ru: "Серый", hy: "Մոխրագույն" },
  { id: "brown", color: "#9a6a45", en: "Brown", ru: "Коричневый", hy: "Շագանակագույն" },
];

export function readOtcSession(): Session | null {
  if (typeof window === "undefined") return null;
  try {
    const raw = sessionStorage.getItem(OTC_SESSION_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<Session>;
    if (typeof parsed?.token !== "string" || !parsed.token || !Array.isArray(parsed.wallets)) return null;
    return parsed as Session;
  } catch {
    return null;
  }
}

export function primaryOtcWallet(session = readOtcSession()): VerifiedWallet | null {
  if (!session?.wallets?.length) return null;
  return session.wallets.find(wallet => wallet.chain === "everscale") ?? session.wallets[0];
}

function storageKey(identity: string) {
  return `${HISTORY_PREFIX}${identity.trim().toLowerCase()}`;
}

export function loadAvatarHistory(identity: string): StoredHistory | null {
  if (typeof window === "undefined" || !identity) return null;
  try {
    const raw = localStorage.getItem(storageKey(identity));
    if (!raw) return null;
    const parsed = JSON.parse(raw) as Partial<StoredHistory>;
    const variants = Array.isArray(parsed.variants)
      ? parsed.variants.filter((variant): variant is AvatarVariant =>
          !!variant &&
          typeof variant.avatar === "string" &&
          variant.avatar.startsWith("data:image/svg+xml") &&
          typeof variant.seed === "string" &&
          (variant.color === null || typeof variant.color === "string") &&
          typeof variant.created_at === "number",
        ).slice(-MAX_VARIANTS)
      : [];
    if (!variants.length) return null;
    const index = Math.min(Math.max(0, Number(parsed.index) || 0), variants.length - 1);
    return { identity: identity.trim().toLowerCase(), variants, index, updated_at: Number(parsed.updated_at) || 0 };
  } catch {
    return null;
  }
}

export function saveAvatarHistory(identity: string, variants: AvatarVariant[], index: number) {
  if (typeof window === "undefined" || !identity || !variants.length) return;
  const trimmed = variants.slice(-MAX_VARIANTS);
  const current = Math.min(Math.max(0, index), trimmed.length - 1);
  try {
    localStorage.setItem(storageKey(identity), JSON.stringify({
      identity: identity.trim().toLowerCase(),
      variants: trimmed,
      index: current,
      updated_at: Date.now(),
    } satisfies StoredHistory));
  } catch {
    // A full or blocked storage only costs the local history.
  }
}

/** The variant selected on this device, if the account has ever saved one. */
export function loadCurrentAvatar(identity: string): string {
  const stored = loadAvatarHistory(identity);
  return stored?.variants[stored.index]?.avatar ?? "";
}

export function resolveAvatarTarget(anonymousId: string): AvatarTarget {
  const session = readOtcSession();
  const wallet = primaryOtcWallet(session);
  if (session && wallet) {
    const fallback = identiconDataUri(wallet.address);
    return {
      identity: wallet.address,
      fallback,
      avatar: loadCurrentAvatar(wallet.address) || wallet.avatar || fallback,
      token: session.token,
      verified: true,
      wallet,
    };
  }
  const identity = anonymousId.trim();
  const fallback = identity ? identiconDataUri(identity) : "";
  return {
    identity,
    fallback,
    avatar: identity ? loadCurrentAvatar(identity) || fallback : "",
    token: "",
    verified: false,
    wallet: null,
  };
}

export function randomAvatarSeed(): string {
  if (typeof crypto !== "undefined" && typeof crypto.getRandomValues === "function") {
    const values = crypto.getRandomValues(new Uint32Array(2));
    return `${values[0].toString(36)}${values[1].toString(36)}`;
  }
  return Math.random().toString(36).slice(2) + Date.now().toString(36);
}

export function makeAvatarVariant(identity: string, seed: string, color: string | null): AvatarVariant {
  return {
    seed,
    color,
    avatar: identiconDataUri(identity, { seed, color: color ?? undefined }),
    created_at: Date.now(),
  };
}

/** Repaint every mounted avatar after a local or server-backed save. */
export function bumpAvatarRevision() {
  avatarRevision.update(value => value + 1);
}

/**
 * Persist the chosen image server-side. Failure is non-fatal: the local copy
 * is already saved and the modal can be opened again when the network returns.
 */
export async function syncAvatarSelection(token: string, avatar: string): Promise<boolean> {
  if (!token) return false;
  const result = await setAvatar(token, avatar);
  const session = readOtcSession();
  if (session) {
    try {
      session.wallets = session.wallets.map(wallet => ({ ...wallet, avatar }));
      sessionStorage.setItem(OTC_SESSION_KEY, JSON.stringify(session));
      window.dispatchEvent(new CustomEvent("pay3flow:otc-session", { detail: session }));
    } catch {
      // The server still has the image; the next session read will catch up.
    }
  }
  return !!result?.avatar;
}

export function paletteFor(color: string | null): AvatarPalette | null {
  if (!color) return null;
  return AVATAR_PALETTES.find(palette => palette.color.toLowerCase() === color.toLowerCase()) ?? null;
}

/** Recover a palette selection from a stored SVG so the matching swatch stays lit. */
export function inferAvatarPalette(avatar: string): string | null {
  if (!avatar) return null;
  let svg = avatar;
  const comma = avatar.indexOf(",");
  if (avatar.startsWith("data:image/svg+xml") && comma >= 0) {
    try {
      svg = avatar.slice(0, comma).includes("base64")
        ? atob(avatar.slice(comma + 1))
        : decodeURIComponent(avatar.slice(comma + 1));
    } catch {
      return null;
    }
  }
  const match = svg.match(/fill="rgb\((\d+),(\d+),(\d+)\)"/i);
  if (!match) return null;
  const rgb = match.slice(1, 4).map(Number);
  let closest: AvatarPalette | null = null;
  let distance = 28;
  for (const palette of AVATAR_PALETTES) {
    const hex = palette.color.slice(1);
    const candidate = [0, 2, 4].map(index => parseInt(hex.slice(index, index + 2), 16));
    const next = Math.hypot(rgb[0] - candidate[0], rgb[1] - candidate[1], rgb[2] - candidate[2]);
    if (next < distance) { distance = next; closest = palette; }
  }
  return closest?.color ?? null;
}
