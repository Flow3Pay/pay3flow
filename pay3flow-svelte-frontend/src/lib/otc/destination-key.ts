// Only needed while the QR payout address is unknown. IndexedDB can retain a
// non-exportable CryptoKey across a reload without sending it to the matcher.
async function keys(publication: string, create: boolean): Promise<CryptoKeyPair> {
  const open = indexedDB.open("pay3flow.otc.destinations", 1);
  open.onupgradeneeded = () => open.result.createObjectStore("keys");
  const db = await new Promise<IDBDatabase>((resolve, reject) => {
    open.onsuccess = () => resolve(open.result);
    open.onerror = () => reject(open.error);
  });
  try {
    const candidate = create ? await crypto.subtle.generateKey("Ed25519", false, ["sign", "verify"]) as CryptoKeyPair : null;
    return await new Promise<CryptoKeyPair>((resolve, reject) => {
      const tx = db.transaction("keys", create ? "readwrite" : "readonly");
      const store = tx.objectStore("keys");
      const read = store.get(publication);
      read.onsuccess = () => {
        if (!read.result && candidate) store.add(candidate, publication);
      };
      tx.onabort = () => reject(tx.error);
      tx.oncomplete = () => {
        const pair = read.result ?? candidate;
        if (pair) resolve(pair);
        else reject(new Error("Use the browser that created this order."));
      };
    });
  } finally {
    db.close();
  }
}

function base64(data: ArrayBuffer) {
  return btoa(String.fromCharCode(...new Uint8Array(data)));
}

export async function destinationKey(publication: string) {
  const { publicKey } = await keys(publication, true);
  return base64(await crypto.subtle.exportKey("raw", publicKey));
}

export async function authorizeDestination(order: string, deposit: string, address: string) {
  const publication = localStorage.getItem(`pay3flow.otc.destination.${order}`);
  if (!publication) throw new Error("Use the browser that created this order.");
  const { privateKey } = await keys(publication, false);
  const message = new TextEncoder().encode(`pay3flow/otc/v3\n${order}\n${deposit}\n${address}`);
  return base64(await crypto.subtle.sign("Ed25519", privateKey, message));
}
