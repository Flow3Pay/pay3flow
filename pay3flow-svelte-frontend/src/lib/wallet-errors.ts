/**
 * Normalize wallet/provider rejections across injected extensions.
 *
 * Wallets reject in several shapes: `Error` instances, plain JSON-RPC objects
 * (`{ code, message, data }`) and bare strings. Treating only `Error` as a
 * message discards the wallet's actual reason and shows a generic request
 * failure instead.
 */

type WalletErrorLike = {
  code?: unknown;
  name?: unknown;
  message?: unknown;
  error?: unknown;
  data?: unknown;
  reason?: unknown;
};

function readMessage(value: unknown): string {
  if (typeof value === "string") return value.trim();
  if (!value || typeof value !== "object") return "";
  try {
    const message = (value as WalletErrorLike).message;
    return typeof message === "string" ? message.trim() : "";
  } catch {
    return "";
  }
}

/** A trader-readable message from an Error, JSON-RPC object or string rejection. */
export function walletErrorMessage(reason: unknown, fallback = "Request failed"): string {
  let message = readMessage(reason);
  if (!message && reason && typeof reason === "object") {
    try {
      const value = reason as WalletErrorLike;
      message = readMessage(value.error) || readMessage(value.data) || readMessage(value.reason);
    } catch {
      // Hostile provider objects must not break error reporting.
    }
  }
  return message || fallback;
}

const rejectionPattern = /user rejected|user denied|rejected by user|denied by user|request rejected|request was rejected|user cancel+ed|action_rejected|отклон/i;

/** True when the provider reported that the trader declined the prompt. */
export function isWalletRejection(reason: unknown, message = walletErrorMessage(reason, "")): boolean {
  if (rejectionPattern.test(message)) return true;
  if (!reason || typeof reason !== "object") return false;
  try {
    const value = reason as WalletErrorLike;
    // 4001 is EIP-1193 user rejection; 6 is EVER Wallet's REJECTED_BY_USER.
    return value.code === 4001 || value.code === 6 || value.name === "UserRejectedRequestError";
  } catch {
    return false;
  }
}

/** Convert a provider rejection into a real Error without losing its message. */
export function walletError(reason: unknown, fallback = "Request failed"): Error {
  if (reason instanceof Error) return reason;
  const error = new Error(walletErrorMessage(reason, fallback)) as Error & { code?: unknown; name?: string };
  if (reason && typeof reason === "object") {
    try {
      const value = reason as WalletErrorLike;
      if (typeof value.code === "number" || typeof value.code === "string") error.code = value.code;
      if (typeof value.name === "string" && value.name) error.name = value.name;
    } catch {
      // Keep the normalized Error even if the rejection cannot be inspected.
    }
  }
  return error;
}
