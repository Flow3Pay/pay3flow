#!/usr/bin/env node
// Derives a deterministic 32-byte treasury key from a BIP39 mnemonic.
// Usage: node scripts/mnemonic-to-key.mjs "word word ..."   (or pipe mnemonic via stdin)
import { pbkdf2Sync, createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';

let mnemonic = process.argv.slice(2).join(' ').trim();
if (!mnemonic) {
  mnemonic = readFileSync(0, 'utf8').trim();
}
if (!mnemonic) {
  console.error('mnemonic required');
  process.exit(1);
}
const seed = pbkdf2Sync(mnemonic, 'mnemonic', 2048, 64, 'sha512');
const key = createHash('sha256').update(seed).digest();
process.stdout.write(key.toString('hex'));
